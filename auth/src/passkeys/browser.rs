//! Keep the browser API's strict field and base64url rules. The WebAuthn
//! library also accepts other encodings, e.g. arrays of bytes.
use super::{BAD_INPUT, DENIED};
use crate::Result;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{Map, Value};
use webauthn_rs_core::proto::{
    AuthenticatorAssertionResponseRaw, AuthenticatorAttachment,
    AuthenticatorAttestationResponseRaw, AuthenticatorTransport, Base64UrlSafeData,
    PublicKeyCredential, RegisterPublicKeyCredential,
};

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Bytes(Base64UrlSafeData);

impl TryFrom<String> for Bytes {
    type Error = &'static str;

    fn try_from(s: String) -> std::result::Result<Self, Self::Error> {
        if s.is_empty() {
            return Err("empty byte string");
        }
        B64.decode(s)
            .map(|data| Self(data.into()))
            .map_err(|_| "invalid base64url")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Credential<R> {
    id: String,
    raw_id: Bytes,
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "authenticatorAttachment")]
    _attachment: Option<AuthenticatorAttachment>,
    #[serde(rename = "clientExtensionResults")]
    _extensions: Map<String, Value>,
    response: R,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Registration {
    #[serde(rename = "clientDataJSON")]
    client: Bytes,
    attestation_object: Bytes,
    transports: Option<Vec<AuthenticatorTransport>>,
    // These convenience copies must never replace the attested data.
    #[serde(rename = "authenticatorData")]
    _authenticator_data: Option<Bytes>,
    #[serde(rename = "publicKey")]
    _public_key: Option<Bytes>,
    #[serde(rename = "publicKeyAlgorithm")]
    _algorithm: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Assertion {
    #[serde(rename = "clientDataJSON")]
    client: Bytes,
    authenticator_data: Bytes,
    signature: Bytes,
    user_handle: Option<Bytes>,
}

fn read<R: DeserializeOwned>(input: Value) -> Result<Credential<R>> {
    let credential: Credential<R> = serde_json::from_value(input).map_err(|_| BAD_INPUT)?;
    if credential.kind != "public-key" {
        return Err(BAD_INPUT);
    }
    if B64.encode(&credential.raw_id.0) != credential.id {
        return Err(DENIED);
    }
    Ok(credential)
}

pub(super) fn registration(input: Value) -> Result<RegisterPublicKeyCredential> {
    let c = read::<Registration>(input)?;
    Ok(RegisterPublicKeyCredential {
        id: c.id,
        raw_id: c.raw_id.0,
        type_: c.kind,
        response: AuthenticatorAttestationResponseRaw {
            attestation_object: c.response.attestation_object.0,
            client_data_json: c.response.client.0,
            transports: c.response.transports,
        },
        extensions: Default::default(),
    })
}

pub(super) fn assertion(input: Value) -> Result<PublicKeyCredential> {
    let c = read::<Assertion>(input)?;
    Ok(PublicKeyCredential {
        id: c.id,
        raw_id: c.raw_id.0,
        type_: c.kind,
        response: AuthenticatorAssertionResponseRaw {
            authenticator_data: c.response.authenticator_data.0,
            signature: c.response.signature.0,
            client_data_json: c.response.client.0,
            user_handle: c.response.user_handle.map(|b| b.0),
        },
        extensions: Default::default(),
    })
}
