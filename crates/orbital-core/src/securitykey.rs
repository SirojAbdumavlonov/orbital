//! Security keys (YubiKey, Nitrokey, SoloKey, …) for signing in over SSH:
//! `sk-ssh-ed25519` and `sk-ecdsa` keys, as `ssh-keygen -t ed25519-sk` makes them.
//!
//! The key file in ~/.ssh holds only a handle; the secret stays in the device,
//! which signs after a touch (and a PIN, when the key asks for it). Orbital
//! talks to the device itself over USB, because macOS's own OpenSSH can't. On
//! Windows only an administrator may, so there the SSH agent does it.

use crate::connecting::ConnectCause;
use crate::error::{Error, Result};
use once_cell::sync::Lazy;
use russh::keys::agent::AgentIdentity;
use russh::keys::ssh_key::private::KeypairData;
use russh::keys::ssh_key::{public, HashAlg};
use russh::keys::{Algorithm, PrivateKey};
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// The PIN must be given for every signature (`-O verify-required`).
const VERIFY: u8 = 0x04;
/// A touch must be asked for.
const PRESENCE: u8 = 0x01;
/// A device gives up on a touch after about 30 seconds.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    NoDevice,
    /// A device is plugged in, but this key wasn't made on it.
    OtherDevice,
    Pin {
        wrong: bool,
    },
    PinBlocked,
    NotTouched,
    Unsupported,
    Other(String),
}

impl Problem {
    /// How a failed sign-in is explained; a PIN is asked for instead.
    pub(crate) fn cause(&self) -> ConnectCause {
        match self {
            Self::NoDevice => ConnectCause::SecurityKeyMissing,
            Self::OtherDevice => ConnectCause::SecurityKeyOther,
            Self::NotTouched => ConnectCause::SecurityKeyNotTouched,
            Self::PinBlocked => ConnectCause::SecurityKeyPinBlocked,
            Self::Unsupported => ConnectCause::SecurityKeyUnsupported,
            Self::Pin { .. } | Self::Other(_) => ConnectCause::SecurityKeyFailed,
        }
    }

    pub(crate) fn detail(&self) -> String {
        match self {
            Self::Other(why) => why.clone(),
            _ => String::new(),
        }
    }
}

impl From<Problem> for Error {
    fn from(p: Problem) -> Self {
        match p {
            Problem::Pin { wrong: true } => Error::InvalidInput("that isn't the PIN of this security key".into()),
            Problem::Pin { wrong: false } => Error::InvalidInput("this security key has a PIN: enter it too".into()),
            Problem::Other(why) => Error::Other(format!("the security key reported a problem: {why}")),
            p => Error::Other(p.cause().sentence("", 0)),
        }
    }
}

impl From<russh::SendError> for Problem {
    fn from(_: russh::SendError) -> Self {
        Self::Other("the server closed the connection while waiting".into())
    }
}

/// What a device signs: `application`, and the hash of `message` it makes itself.
pub struct Request<'a> {
    pub application: &'a str,
    pub handle: &'a [u8],
    pub message: &'a [u8],
    pub pin: Option<&'a str>,
    pub touch: bool,
}

/// The signature as the device gives it: 64 bytes for Ed25519, DER for ECDSA.
#[derive(Debug, Clone)]
pub struct Signed {
    pub signature: Vec<u8>,
    pub flags: u8,
    pub counter: u32,
}

/// A key pair made in a device.
pub struct Made {
    pub handle: Vec<u8>,
    /// 32 bytes (Ed25519), or an uncompressed P-256 point (65 bytes).
    pub public: Vec<u8>,
}

/// The device. Tests use one in software.
pub trait Authenticator: Send + Sync {
    fn sign(&self, r: &Request<'_>) -> std::result::Result<Signed, Problem>;
    fn make(&self, application: &str, pin: Option<&str>) -> std::result::Result<Made, Problem>;
}

static DEVICE: Lazy<RwLock<Arc<dyn Authenticator>>> = Lazy::new(|| RwLock::new(Arc::new(usb::Usb)));

/// Tests put a software device here.
pub fn set_authenticator(a: Arc<dyn Authenticator>) {
    *DEVICE.write().unwrap_or_else(|p| p.into_inner()) = a;
}

type Listener = Box<dyn Fn(Option<&str>) + Send + Sync>;
static TOUCH: Lazy<RwLock<Option<Listener>>> = Lazy::new(|| RwLock::new(None));

/// `f` hears when a device waits for a touch (what for), and None when it no longer does.
pub fn on_touch(f: impl Fn(Option<&str>) + Send + Sync + 'static) {
    *TOUCH.write().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(f));
}

fn tell(what: Option<&str>) {
    if let Some(f) = TOUCH.read().unwrap_or_else(|p| p.into_inner()).as_ref() {
        f(what);
    }
}

/// Ends the "touch your key" note however the work ends (also when it's cancelled).
struct Waiting;
impl Drop for Waiting {
    fn drop(&mut self) {
        tell(None);
    }
}

async fn with_device<T: Send + 'static>(
    what: &str,
    work: impl FnOnce(&dyn Authenticator) -> std::result::Result<T, Problem> + Send + 'static,
) -> std::result::Result<T, Problem> {
    let device = DEVICE.read().unwrap_or_else(|p| p.into_inner()).clone();
    tell(Some(what));
    let _waiting = Waiting;
    match tokio::time::timeout(PATIENCE, tokio::task::spawn_blocking(move || work(&*device))).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => Err(Problem::Other("it couldn't be opened".into())),
        Err(_) => Err(Problem::NotTouched),
    }
}

/// The parts of a security key's file that are needed to sign.
#[derive(Clone)]
struct SkKey {
    application: String,
    handle: Vec<u8>,
    flags: u8,
}

fn parts(key: &PrivateKey) -> Option<SkKey> {
    let (application, handle, flags) = match key.key_data() {
        KeypairData::SkEd25519(k) => (k.public().application(), k.key_handle(), k.flags()),
        KeypairData::SkEcdsaSha2NistP256(k) => (k.public().application(), k.key_handle(), k.flags()),
        _ => return None,
    };
    Some(SkKey {
        application: application.to_string(),
        handle: handle.to_vec(),
        flags,
    })
}

/// Signs a sign-in with the device.
pub(crate) struct Signer {
    key: SkKey,
    host: String,
    pin: Option<zeroize::Zeroizing<String>>,
}

impl Signer {
    /// None for an ordinary key.
    pub(crate) fn new(key: &PrivateKey, host: &str, pin: Option<&str>) -> Option<Self> {
        Some(Self {
            key: parts(key)?,
            host: host.into(),
            pin: pin.map(|p| zeroize::Zeroizing::new(p.to_string())),
        })
    }

    /// The key says so itself, so it's asked for before the device blinks.
    pub(crate) fn needs_pin(&self) -> bool {
        self.key.flags & VERIFY != 0 && self.pin.is_none()
    }
}

impl russh::Signer for Signer {
    type Error = Problem;

    async fn auth_sign(&mut self, id: &AgentIdentity, _: Option<HashAlg>, to_sign: Vec<u8>) -> std::result::Result<Vec<u8>, Problem> {
        let algorithm = match id {
            AgentIdentity::PublicKey { key, .. } => key.algorithm(),
            AgentIdentity::Certificate { certificate, .. } => certificate.public_key().algorithm(),
        };
        let (key, pin, message) = (self.key.clone(), self.pin.clone(), to_sign.clone());
        let signed = with_device(&self.host, move |d| {
            d.sign(&Request {
                application: &key.application,
                handle: &key.handle,
                message: &message,
                pin: pin.as_ref().map(|p| p.as_str()),
                touch: key.flags & PRESENCE != 0,
            })
        })
        .await?;
        let blob = signature_blob(&algorithm, &signed)?;
        let mut out = to_sign;
        put(&mut out, &blob);
        Ok(out)
    }
}

/// An SSH string: its length, then its bytes.
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

/// The signature as PROTOCOL.u2f writes it: algorithm, signature, flags, counter.
fn signature_blob(algorithm: &Algorithm, s: &Signed) -> std::result::Result<Vec<u8>, Problem> {
    let odd = || Problem::Other("its signature has an unknown form".into());
    let inner = match algorithm {
        Algorithm::SkEd25519 if s.signature.len() == 64 => s.signature.clone(),
        Algorithm::SkEcdsaSha2NistP256 => {
            let (r, rest) = der_integer(s.signature.get(2..).filter(|_| s.signature[0] == 0x30).ok_or_else(odd)?).ok_or_else(odd)?;
            let (t, _) = der_integer(rest).ok_or_else(odd)?;
            let mut v = Vec::new();
            put(&mut v, r);
            put(&mut v, t);
            v
        }
        _ => return Err(odd()),
    };
    let mut out = Vec::new();
    put(&mut out, algorithm.as_str().as_bytes());
    put(&mut out, &inner);
    out.push(s.flags);
    out.extend_from_slice(&s.counter.to_be_bytes());
    Ok(out)
}

/// One DER INTEGER (written the same way as an SSH mpint) and what follows it.
fn der_integer(d: &[u8]) -> Option<(&[u8], &[u8])> {
    let len = usize::from(*d.get(1)?);
    if d[0] != 0x02 || len == 0 || len > 33 {
        return None;
    }
    Some((d.get(2..2 + len)?, d.get(2 + len..)?))
}

/// The application ssh-keygen uses too.
const APPLICATION: &str = "ssh:";

/// Make a key pair in the plugged-in device. The result is what goes into the
/// key file: useless without the device. `verify`: every sign-in asks for the PIN.
pub async fn make(pin: Option<&str>, verify: bool) -> Result<PrivateKey> {
    let pin = pin.filter(|p| !p.is_empty()).map(|p| zeroize::Zeroizing::new(p.to_string()));
    if verify && pin.is_none() {
        return Err(Error::InvalidInput(
            "asking for the PIN at every sign-in needs a PIN: enter the one this key has".into(),
        ));
    }
    let made = with_device("", move |d| d.make(APPLICATION, pin.as_ref().map(|p| p.as_str()))).await?;
    let odd = |e: russh::keys::ssh_key::Error| Error::Other(format!("the security key sent a key Orbital can't read: {e}"));
    let flags = PRESENCE | if verify { VERIFY } else { 0 };
    // The public keys are read the way they arrive over SSH: their type has no other way in.
    let mut blob = Vec::new();
    let ed25519 = made.public.len() == 32;
    if ed25519 {
        put(&mut blob, Algorithm::SkEd25519.as_str().as_bytes());
    } else {
        put(&mut blob, Algorithm::SkEcdsaSha2NistP256.as_str().as_bytes());
        put(&mut blob, b"nistp256");
    }
    put(&mut blob, &made.public);
    put(&mut blob, APPLICATION.as_bytes());
    let public = russh::keys::PublicKey::from_bytes(&blob).map_err(odd)?;
    let pair = match public.key_data() {
        public::KeyData::SkEd25519(p) => {
            KeypairData::SkEd25519(russh::keys::ssh_key::private::SkEd25519::new(p.clone(), flags, made.handle).map_err(odd)?)
        }
        public::KeyData::SkEcdsaSha2NistP256(p) => KeypairData::SkEcdsaSha2NistP256(
            russh::keys::ssh_key::private::SkEcdsaSha2NistP256::new(p.clone(), flags, made.handle).map_err(odd)?,
        ),
        _ => return Err(Error::Other("the security key sent an unknown kind of key".into())),
    };
    PrivateKey::new(pair, "").map_err(odd)
}

#[cfg(windows)]
mod usb {
    use super::*;
    pub struct Usb;
    impl Authenticator for Usb {
        fn sign(&self, _: &Request<'_>) -> std::result::Result<Signed, Problem> {
            Err(Problem::Unsupported)
        }
        fn make(&self, _: &str, _: Option<&str>) -> std::result::Result<Made, Problem> {
            Err(Problem::Unsupported)
        }
    }
}

#[cfg(not(windows))]
mod usb {
    use super::*;
    use ctap_hid_fido2::fidokey::get_assertion::get_assertion_params::GetAssertionArgsBuilder;
    use ctap_hid_fido2::fidokey::make_credential::make_credential_params::{CredentialSupportedKeyType, MakeCredentialArgsBuilder};
    use ctap_hid_fido2::fidokey::FidoKeyHid;
    use ctap_hid_fido2::public_key_credential_user_entity::PublicKeyCredentialUserEntity;
    use ctap_hid_fido2::{get_fidokey_devices, LibCfg};

    pub struct Usb;

    /// The library's errors are text that starts with the device's code.
    pub(super) fn problem(e: impl std::fmt::Display) -> Problem {
        let text = e.to_string();
        let has = |codes: &[&str]| codes.iter().any(|c| text.contains(c));
        if has(&["0x2E "]) {
            Problem::OtherDevice
        } else if has(&["0x31 ", "0x33 "]) {
            Problem::Pin { wrong: true }
        } else if has(&["0x32 ", "0x34 "]) {
            Problem::PinBlocked
        } else if has(&["0x36 "]) {
            Problem::Pin { wrong: false }
        } else if has(&["0x2F ", "0x3A ", "0x27 ", "0x05 "]) {
            Problem::NotTouched
        } else if has(&["0x35 "]) {
            Problem::Other("it has no PIN yet; set one first with its maker's app".into())
        } else {
            Problem::Other(text.chars().take(200).collect())
        }
    }

    fn devices() -> std::result::Result<Vec<FidoKeyHid>, Problem> {
        let mut cfg = LibCfg::init();
        cfg.enable_log = false;
        cfg.enable_keep_alive_msg = false;
        let found = get_fidokey_devices();
        if found.is_empty() {
            return Err(Problem::NoDevice);
        }
        let open: Vec<_> = found.into_iter().filter_map(|d| FidoKeyHid::new(&[d.param], &cfg).ok()).collect();
        if open.is_empty() {
            let why = if cfg!(target_os = "linux") {
                "this computer doesn't let programs use it; install your distribution's udev rules for security keys (libfido2)"
            } else {
                "it couldn't be opened; another program may be using it"
            };
            return Err(Problem::Other(why.into()));
        }
        Ok(open)
    }

    fn ask(d: &FidoKeyHid, r: &Request<'_>, touch: bool) -> std::result::Result<Signed, Problem> {
        let mut b = GetAssertionArgsBuilder::new(r.application, r.message)
            .credential_id(r.handle)
            .without_pin_and_uv();
        if let Some(pin) = r.pin {
            b = b.pin(pin);
        }
        if !touch {
            b = b.without_up();
        }
        let a = d.get_assertion_with_args(&b.build()).map_err(problem)?;
        let a = a.into_iter().next().ok_or_else(|| Problem::Other("it sent no signature".into()))?;
        // rpIdHash (32), flags, counter
        let flags = *a.auth_data.get(32).ok_or_else(|| Problem::Other("its answer is cut off".into()))?;
        Ok(Signed {
            signature: a.signature,
            flags,
            counter: a.sign_count,
        })
    }

    impl Authenticator for Usb {
        fn sign(&self, r: &Request<'_>) -> std::result::Result<Signed, Problem> {
            let all = devices()?;
            if all.len() == 1 {
                return ask(&all[0], r, r.touch);
            }
            // Several are plugged in: only the one that knows the key should blink.
            let quiet = Request { pin: None, ..*r };
            for d in &all {
                match ask(d, &quiet, false) {
                    Err(Problem::OtherDevice) => {}
                    _ => return ask(d, r, r.touch),
                }
            }
            Err(Problem::OtherDevice)
        }

        fn make(&self, application: &str, pin: Option<&str>) -> std::result::Result<Made, Problem> {
            let mut all = devices()?;
            if all.len() > 1 {
                return Err(Problem::Other("more than one is plugged in; leave only the one to use".into()));
            }
            let d = all.remove(0);
            let challenge = uuid::Uuid::new_v4().into_bytes();
            let user = PublicKeyCredentialUserEntity::new(Some(&[0; 32]), Some("openssh"), Some("openssh"));
            let mut b = MakeCredentialArgsBuilder::new(application, &challenge)
                .key_type(CredentialSupportedKeyType::Ed25519)
                .key_type(CredentialSupportedKeyType::Ecdsa256)
                .user_entity(&user)
                .without_pin_and_uv();
            if let Some(pin) = pin {
                b = b.pin(pin);
            }
            let a = d.make_credential_with_args(&b.build()).map_err(problem)?;
            Ok(Made {
                handle: a.credential_descriptor.id,
                public: a.credential_publickey.der,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_are_written_the_ssh_way() {
        let s = Signed {
            signature: vec![7; 64],
            flags: 1,
            counter: 9,
        };
        let b = signature_blob(&Algorithm::SkEd25519, &s).unwrap();
        assert_eq!(&b[4..30], b"sk-ssh-ed25519@openssh.com");
        assert_eq!(b[30..34], 64u32.to_be_bytes());
        assert_eq!(b[98..], [1, 0, 0, 0, 9]);

        // SEQUENCE { INTEGER 00 80.., INTEGER 05 }
        let der = vec![0x30, 7, 0x02, 2, 0x00, 0x80, 0x02, 1, 5];
        let b = signature_blob(
            &Algorithm::SkEcdsaSha2NistP256,
            &Signed {
                signature: der,
                ..s.clone()
            },
        )
        .unwrap();
        let at = 4 + "sk-ecdsa-sha2-nistp256@openssh.com".len();
        assert_eq!(b[at..at + 4], 11u32.to_be_bytes());
        assert_eq!(b[at + 4..at + 15], [0, 0, 0, 2, 0, 0x80, 0, 0, 0, 1, 5]);
        for bad in [vec![], vec![0x30], vec![0x30, 2, 2, 40], vec![0x30, 3, 2, 1]] {
            assert!(signature_blob(
                &Algorithm::SkEcdsaSha2NistP256,
                &Signed {
                    signature: bad,
                    ..s.clone()
                }
            )
            .is_err());
        }
        assert!(signature_blob(&Algorithm::Ed25519, &s).is_err());
    }

    #[cfg(not(windows))]
    #[test]
    fn device_errors_become_plain_reasons() {
        let p = usb::problem;
        assert_eq!(
            p("0x2E CTAP2_ERR_NO_CREDENTIALS    No valid credentials provided."),
            Problem::OtherDevice
        );
        assert_eq!(p("0x31 CTAP2_ERR_PIN_INVALID   PIN Invalid."), Problem::Pin { wrong: true });
        assert_eq!(p("0x36 CTAP2_ERR_PIN_REQUIRED  PIN"), Problem::Pin { wrong: false });
        assert_eq!(p("0x34 CTAP2_ERR_PIN_AUTH_BLOCKED"), Problem::PinBlocked);
        assert_eq!(p("0x2F CTAP2_ERR_USER_ACTION_TIMEOUT"), Problem::NotTouched);
        assert!(matches!(p("read error"), Problem::Other(_)));
    }
}
