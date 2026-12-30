//! Firma digital con certificado: PKCS#7 separado, RSA con SHA-256.
use super::{Msg, Res};
use cms::builder::{SignedDataBuilder, SignerInfoBuilder};
use cms::cert::{CertificateChoices, IssuerAndSerialNumber};
use cms::signed_data::{EncapsulatedContentInfo, SignerIdentifier};
use lopdf::{Document, Object, StringFormat, dictionary};
use p12_keystore::{Certificate as P12Cert, KeyStore, KeyStoreEntry, Pkcs12ImportPolicy, PrivateKey, PrivateKeyChain};
use rsa::pkcs1v15::{Signature, SigningKey};
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey};
use rsa::rand_core::{OsRng, RngCore};
use rsa::{RsaPrivateKey, RsaPublicKey};
use sha2::{Digest, Sha256};
use std::str::FromStr;
use std::time::Duration;
use x509_cert::Certificate;
use x509_cert::builder::{Builder, CertificateBuilder, Profile};
use x509_cert::der::{Decode, Encode};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned};
use x509_cert::time::Validity;

const SHA256: x509_cert::der::oid::ObjectIdentifier = x509_cert::der::oid::ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
/// Lugar reservado para la firma, en bytes. Alcanza para una cadena de varios certificados.
const ROOM: usize = 12_288;

pub struct Identity {
    key: SigningKey<Sha256>,
    chain: Vec<Certificate>,
    pub name: String,
}

/// Crea un certificado propio, válido por cinco años, y lo devuelve como `.p12`.
pub fn create_p12(name: &str, email: &str, password: &str) -> Res<Vec<u8>> {
    const WHAT: &str = "No pude crear el certificado";
    if name.trim().is_empty() || password.is_empty() {
        return Err("Hace falta un nombre y una contraseña".into());
    }
    let private = RsaPrivateKey::new(&mut OsRng, 2048).msg(WHAT)?;
    let public = RsaPublicKey::from(&private).to_public_key_der().msg(WHAT)?;
    let esc = |s: &str| -> String { s.trim().chars().flat_map(|c| if ",+\"\\<>;=#".contains(c) { vec!['\\', c] } else { vec![c] }).collect() };
    let mut dn = format!("CN={}", esc(name));
    if !email.trim().is_empty() {
        dn = format!("emailAddress={},{dn}", esc(email));
    }
    let dn = Name::from_str(&dn).msg(WHAT)?;
    let mut serial = [0u8; 16];
    OsRng.fill_bytes(&mut serial);
    serial[0] = serial[0] & 0x7F | 1;
    let signer = SigningKey::<Sha256>::new(private.clone());
    let cert = CertificateBuilder::new(
        Profile::Leaf { issuer: dn.clone(), enable_key_agreement: false, enable_key_encipherment: false },
        SerialNumber::new(&serial).msg(WHAT)?,
        Validity::from_now(Duration::from_secs(5 * 365 * 86400)).msg(WHAT)?,
        dn,
        SubjectPublicKeyInfoOwned::try_from(public.as_bytes()).msg(WHAT)?,
        &signer,
    )
    .msg(WHAT)?
    .build::<Signature>()
    .msg(WHAT)?;
    let key = PrivateKey::from_der(private.to_pkcs8_der().msg(WHAT)?.as_bytes()).msg(WHAT)?;
    let cert = P12Cert::from_der(&cert.to_der().msg(WHAT)?).msg(WHAT)?;
    let mut ks = KeyStore::new();
    let id = p12_keystore::LocalKeyId(vec![1]);
    ks.add_entry(name.trim(), KeyStoreEntry::PrivateKeyChain(PrivateKeyChain::new(id, key, [cert])));
    ks.writer(password).write().msg(WHAT)
}

pub fn open_p12(bytes: &[u8], password: &str) -> Res<Identity> {
    let ks = KeyStore::from_pkcs12(bytes, password, Pkcs12ImportPolicy::Relaxed)
        .map_err(|_| "No pude abrir el certificado: revisá la contraseña".to_string())?;
    let (_, c) = ks.private_key_chain().ok_or("El archivo no tiene una clave privada")?;
    let key = RsaPrivateKey::from_pkcs8_der(c.key().as_der()).map_err(|_| "Por ahora sólo se admiten certificados RSA".to_string())?;
    let chain: Vec<Certificate> = c.certs().iter().map(|c| Certificate::from_der(c.as_der())).collect::<Result<_, _>>().unread("No pude leer el certificado")?;
    let name = common_name(chain.first().ok_or("El archivo no tiene un certificado")?);
    Ok(Identity { key: SigningKey::new(key), chain, name })
}

fn common_name(c: &Certificate) -> String {
    let cn = x509_cert::der::oid::ObjectIdentifier::new_unwrap("2.5.4.3");
    let subject = &c.tbs_certificate.subject;
    let found = subject.0.iter().flat_map(|r| r.0.iter()).find(|a| a.oid == cn);
    found.map(|a| String::from_utf8_lossy(a.value.value()).into_owned()).unwrap_or_else(|| subject.to_string())
}

impl Identity {
    fn pkcs7(&self, digest: &[u8]) -> Res<Vec<u8>> {
        const WHAT: &str = "No pude firmar";
        let alg = AlgorithmIdentifierOwned { oid: SHA256, parameters: None };
        let content = EncapsulatedContentInfo {
            econtent_type: x509_cert::der::oid::ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1"),
            econtent: None,
        };
        let tbs = &self.chain[0].tbs_certificate;
        let sid = SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
            issuer: tbs.issuer.clone(),
            serial_number: tbs.serial_number.clone(),
        });
        let mut info = SignerInfoBuilder::new(&self.key, sid, alg.clone(), &content, Some(digest)).msg(WHAT)?;
        info.add_signed_attribute(cms::builder::create_signing_time_attribute().msg(WHAT)?).msg(WHAT)?;
        let mut b = SignedDataBuilder::new(&content);
        b.add_digest_algorithm(alg).msg(WHAT)?;
        for c in &self.chain {
            b.add_certificate(CertificateChoices::Certificate(c.clone())).msg(WHAT)?;
        }
        b.add_signer_info::<SigningKey<Sha256>, Signature>(info).msg(WHAT)?;
        b.build().msg(WHAT)?.to_der().msg(WHAT)
    }
}

/// `D:AAAAMMDDHHMMSSZ` en UTC.
fn pdf_date() -> String {
    let t = super::store::now();
    let (days, s) = ((t / 86400) as i64, t % 86400);
    // Días a fecha civil (algoritmo de Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("D:{y:04}{m:02}{d:02}{:02}{:02}{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// Firma el documento completo. Cualquier cambio posterior invalida la firma.
pub fn sign(mut doc: Document, id: &Identity, reason: &str) -> Res<Vec<u8>> {
    const WHAT: &str = "No pude firmar";
    let page = doc.page_iter().next().ok_or("No hay páginas para firmar")?;
    let mut sig = dictionary! {
        "Type" => "Sig", "Filter" => "Adobe.PPKLite", "SubFilter" => "adbe.pkcs7.detached",
        "ByteRange" => vec![Object::Integer(0), 9_999_999_999i64.into(), 9_999_999_999i64.into(), 9_999_999_999i64.into()],
        "Contents" => Object::String(vec![0; ROOM], StringFormat::Hexadecimal),
        "Name" => lopdf::text_string(&id.name), "M" => Object::string_literal(pdf_date())
    };
    if !reason.trim().is_empty() {
        sig.set("Reason", lopdf::text_string(reason.trim()));
    }
    let sig = doc.add_object(sig);
    let field = doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => lopdf::text_string("Firma Pdfcito"),
        "V" => sig, "P" => page, "F" => 132, "Rect" => vec![0.into(), 0.into(), 0.into(), 0.into()]
    });
    let p = doc.get_dictionary_mut(page).msg(WHAT)?;
    let mut annots = p.get(b"Annots").and_then(|a| a.as_array()).cloned().unwrap_or_default();
    annots.push(field.into());
    p.set("Annots", annots);
    let cat = doc.catalog_mut().msg(WHAT)?;
    let mut form = cat.get(b"AcroForm").and_then(|f| f.as_dict()).cloned().unwrap_or_default();
    let mut fields = form.get(b"Fields").and_then(|f| f.as_array()).cloned().unwrap_or_default();
    fields.push(field.into());
    form.set("Fields", fields);
    form.set("SigFlags", 3);
    cat.set("AcroForm", form);

    let mut out = vec![];
    doc.save_to(&mut out).msg(WHAT)?;
    let zeros = vec![b'0'; ROOM * 2];
    let hex = find(&out, &zeros).ok_or(WHAT)?;
    let br = find(&out, b"/ByteRange").ok_or(WHAT)?;
    let open = br + out[br..].iter().position(|b| *b == b'[').ok_or(WHAT)?;
    let close = br + out[br..].iter().position(|b| *b == b']').ok_or(WHAT)?;
    // El hueco incluye los `<` y `>` que rodean la firma.
    let (gap0, gap1) = (hex - 1, hex + zeros.len() + 1);
    let mut range = format!("[0 {gap0} {gap1} {}", out.len() - gap1);
    if range.len() > close - open {
        return Err(WHAT.into());
    }
    range.extend(std::iter::repeat_n(' ', close - open - range.len()));
    out[open..close].copy_from_slice(range.as_bytes());
    let mut h = Sha256::new();
    h.update(&out[..gap0]);
    h.update(&out[gap1..]);
    let der = id.pkcs7(&h.finalize())?;
    if der.len() > ROOM {
        return Err("La cadena de certificados es demasiado larga".into());
    }
    for (i, b) in der.iter().enumerate() {
        out[hex + i * 2..hex + i * 2 + 2].copy_from_slice(format!("{b:02x}").as_bytes());
    }
    Ok(out)
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    if n.iter().all(|b| *b == b'0') {
        // Buscar millones de ceros ventana a ventana sería cuadrático.
        let mut run = 0;
        for (i, b) in h.iter().enumerate() {
            run = if *b == b'0' { run + 1 } else { 0 };
            if run == n.len() {
                return Some(i + 1 - n.len());
            }
        }
        return None;
    }
    h.windows(n.len()).position(|w| w == n)
}
