use std::{net::SocketAddrV4, sync::Arc, time::Duration};

use anyhow::{bail, Context, Result};
use ed25519_dalek::{Signature, Signer, VerifyingKey};
use quinn::{
    crypto::rustls::{QuicClientConfig, QuicServerConfig},
    Connection, Endpoint, RecvStream, SendStream,
};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};
use tokio::{
    net::UdpSocket,
    time::{interval, timeout},
};

use super::{direct, protocol::DirectOffer};
use crate::identity::keys::Identity;

const CERTIFICATE_NAME: &str = "ghost.local";
const OFFER_LABEL: &[u8] = b"ghost-direct-offer-v1";
const PUNCH_LABEL: &[u8] = b"ghost-punch-v1";
const PUNCH_MAGIC: &[u8] = b"GHOST-PUNCH-1";
const ALPN: &[u8] = b"ghost-direct-v1";
const KEY_EXPORT_LABEL: &[u8] = b"ghost-direct-keys-v1";
const DIRECT_CONFIRMATION: &[u8] = b"GHOST-DIRECT-1";
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(15);
const PUNCH_TIMEOUT: Duration = Duration::from_secs(5);
const PROBE_INTERVAL: Duration = Duration::from_millis(100);
const PROBE_OVERLAP_COUNT: usize = 3;
const PROBE_BUFFER_BYTES: usize = 128;
const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(2);
const IDLE_TIMEOUT: Duration = Duration::from_secs(6);

pub(crate) struct Prepared {
    socket: UdpSocket,
    certificate: CertificateDer<'static>,
    private_key: PrivatePkcs8KeyDer<'static>,
    pub offer: DirectOffer,
}

pub(crate) struct Link {
    pub endpoint: Endpoint,
    pub connection: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
    pub send_key: [u8; 32],
    pub receive_key: [u8; 32],
    pub tag: [u8; 32],
}

fn binding(key: &[u8; 32], signer: &[u8; 32], receiver: &[u8; 32], offer: &DirectOffer) -> Vec<u8> {
    let mut hash = Sha256::new();
    hash.update(OFFER_LABEL);
    hash.update(key);
    hash.update(signer);
    hash.update(receiver);
    hash.update([offer.attempt]);
    hash.update(offer.endpoint.ip().octets());
    hash.update(offer.endpoint.port().to_be_bytes());
    hash.update(offer.fingerprint);
    hash.finalize().to_vec()
}

pub(crate) async fn prepare(
    server: &str,
    attempt: u8,
    key: &[u8; 32],
    me: &Identity,
    peer: &[u8; 32],
) -> Result<Prepared> {
    let (socket, address) = direct::discovery_endpoint(server).await?;
    prepare_socket(socket, address, attempt, key, me, peer)
}

fn prepare_socket(
    socket: UdpSocket,
    address: SocketAddrV4,
    attempt: u8,
    key: &[u8; 32],
    me: &Identity,
    peer: &[u8; 32],
) -> Result<Prepared> {
    let generated = rcgen::generate_simple_self_signed(vec![CERTIFICATE_NAME.into()])?;
    let certificate = generated.cert.der().clone();
    let private_key = PrivatePkcs8KeyDer::from(generated.signing_key.serialize_der());
    let mut offer = DirectOffer {
        attempt,
        endpoint: address,
        fingerprint: Sha256::digest(certificate.as_ref()).into(),
        certificate: certificate.to_vec(),
        signature: [0; 64],
    };
    offer.signature = me
        .identity
        .sign(&binding(key, &me.identity_public(), peer, &offer))
        .to_bytes();
    Ok(Prepared {
        socket,
        certificate,
        private_key,
        offer,
    })
}

pub(crate) fn verify_offer(
    offer: &DirectOffer,
    key: &[u8; 32],
    me: &[u8; 32],
    peer: &[u8; 32],
) -> Result<()> {
    let fingerprint: [u8; 32] = Sha256::digest(&offer.certificate).into();
    if fingerprint != offer.fingerprint {
        bail!("Direct certificate fingerprint mismatch");
    }
    VerifyingKey::from_bytes(peer)?
        .verify_strict(
            &binding(key, peer, me, offer),
            &Signature::from_bytes(&offer.signature),
        )
        .context("Direct offer is not bound to this identity and session")
}

pub(crate) async fn establish(
    prepared: Prepared,
    peer: DirectOffer,
    key: [u8; 32],
    client: bool,
) -> Result<Link> {
    timeout(CONNECTION_TIMEOUT, async move {
        let mut hash = Sha256::new();
        hash.update(PUNCH_LABEL);
        hash.update(key);
        let (first, second) = if client {
            (prepared.offer.fingerprint, peer.fingerprint)
        } else {
            (peer.fingerprint, prepared.offer.fingerprint)
        };
        hash.update(first);
        hash.update(second);
        hash.update([peer.attempt]);
        let mut probe = PUNCH_MAGIC.to_vec();
        probe.extend_from_slice(&hash.finalize());
        let socket = &prepared.socket;
        timeout(PUNCH_TIMEOUT, async {
            let mut tick = interval(PROBE_INTERVAL);
            let mut buffer = [0; PROBE_BUFFER_BYTES];
            loop {
                tokio::select! {
                    _ = tick.tick() => { socket.send_to(&probe, peer.endpoint).await?; }
                    packet = socket.recv_from(&mut buffer) => {
                        let (length, source) = packet?;
                        if source == peer.endpoint.into() && buffer[..length] == probe {
                            // Leave a short overlap for the peer still doing connectivity checks.
                            for _ in 0..PROBE_OVERLAP_COUNT {
                                socket.send_to(&probe, peer.endpoint).await?;
                                tokio::time::sleep(PROBE_INTERVAL).await;
                            }

                            return Ok::<(), anyhow::Error>(());
                        }
                    }
                }
            }
        })
        .await
        .context("UDP hole punching timed out")??;

        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut roots = rustls::RootCertStore::empty();
        roots.add(CertificateDer::from(peer.certificate.clone()))?;
        let client_verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
            Arc::new(roots.clone()),
            provider.clone(),
        )
        .build()?;
        let mut server_tls = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_client_cert_verifier(client_verifier)
            .with_single_cert(
                vec![prepared.certificate.clone()],
                prepared.private_key.clone_key().into(),
            )?;
        server_tls.alpn_protocols = vec![ALPN.to_vec()];
        let mut server =
            quinn::ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(server_tls)?));
        let mut transport = quinn::TransportConfig::default();
        transport.keep_alive_interval(Some(KEEP_ALIVE_INTERVAL));
        transport.max_idle_timeout(Some(IDLE_TIMEOUT.try_into()?));
        transport.max_concurrent_bidi_streams(1u32.into());
        transport.max_concurrent_uni_streams(0u32.into());
        server.transport_config(Arc::new(transport));
        let mut endpoint = Endpoint::new(
            Default::default(),
            Some(server),
            prepared.socket.into_std()?,
            Arc::new(quinn::TokioRuntime),
        )?;
        let mut client_tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_root_certificates(roots)
            .with_client_auth_cert(vec![prepared.certificate], prepared.private_key.into())?;
        client_tls.alpn_protocols = vec![ALPN.to_vec()];
        let mut client_config =
            quinn::ClientConfig::new(Arc::new(QuicClientConfig::try_from(client_tls)?));
        let mut transport = quinn::TransportConfig::default();
        transport.keep_alive_interval(Some(KEEP_ALIVE_INTERVAL));
        transport.max_idle_timeout(Some(IDLE_TIMEOUT.try_into()?));
        client_config.transport_config(Arc::new(transport));
        endpoint.set_default_client_config(client_config);
        let connection = if client {
            endpoint
                .connect(peer.endpoint.into(), CERTIFICATE_NAME)?
                .await?
        } else {
            loop {
                let incoming = endpoint.accept().await.context("QUIC endpoint closed")?;
                if incoming.remote_address() != peer.endpoint.into() {
                    incoming.refuse();
                    continue;
                }
                if let Ok(connection) = incoming.await {
                    break connection;
                }
            }
        };
        let identity = connection
            .peer_identity()
            .context("Missing QUIC peer certificate")?;
        let certificates = identity
            .downcast::<Vec<CertificateDer<'static>>>()
            .map_err(|_| anyhow::anyhow!("Unexpected QUIC identity"))?;
        let certificate = certificates
            .first()
            .context("Empty QUIC certificate chain")?;
        let fingerprint: [u8; 32] = Sha256::digest(certificate.as_ref()).into();
        if fingerprint != peer.fingerprint {
            bail!("QUIC peer certificate pin mismatch");
        }
        let mut material = [0u8; 96];
        connection
            .export_keying_material(&mut material, KEY_EXPORT_LABEL, &key)
            .map_err(|_| anyhow::anyhow!("QUIC key export failed"))?;
        let (send_key, receive_key) = if client {
            (&material[..32], &material[32..64])
        } else {
            (&material[32..64], &material[..32])
        };
        let (mut send, mut recv) = if client {
            connection.open_bi().await?
        } else {
            connection.accept_bi().await?
        };
        // Confirm mutual TLS completion and make the client-opened stream visible.
        if client {
            send.write_all(DIRECT_CONFIRMATION).await?;
            let mut hello = [0; DIRECT_CONFIRMATION.len()];
            recv.read_exact(&mut hello).await?;
            if hello != DIRECT_CONFIRMATION {
                bail!("Invalid direct confirmation");
            }
        } else {
            let mut hello = [0; DIRECT_CONFIRMATION.len()];
            recv.read_exact(&mut hello).await?;
            if hello != DIRECT_CONFIRMATION {
                bail!("Invalid direct confirmation");
            }
            send.write_all(&hello).await?;
        }
        Ok(Link {
            endpoint,
            connection,
            send,
            recv,
            send_key: send_key.try_into().unwrap(),
            receive_key: receive_key.try_into().unwrap(),
            tag: material[64..].try_into().unwrap(),
        })
    })
    .await
    .context("Direct connection timed out")?
}

#[cfg(test)]
#[path = "tests/quic_tests.rs"]
mod tests;
