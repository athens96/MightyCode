//! Adapt SimpleWebAuthn's nested JSON to passkey-auth's response types.
use super::{BAD_INPUT, DENIED};
use crate::Result;
use passkey_auth::{AuthenticationResponse, RegistrationResponse};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{Map, Value};

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Bytes(String);

impl TryFrom<String> for Bytes {
    type Error = &'static str;

    fn try_from(s: String) -> std::result::Result<Self, Self::Error> {
        if s.is_empty()
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("expected base64url");
        }
        Ok(Self(s))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Attachment {
    Platform,
    CrossPlatform,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Credential<R> {
    id: Bytes,
    raw_id: Bytes,
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "authenticatorAttachment")]
    _attachment: Option<Attachment>,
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
    #[serde(default)]
    transports: Vec<String>,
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
    // Serde also accepts positional arrays for named structs. The browser
    // contract requires objects and permits omission but not explicit nulls.
    let fields = input.as_object().ok_or(BAD_INPUT)?;
    let response = input["response"].as_object().ok_or(BAD_INPUT)?;
    if fields.values().chain(response.values()).any(Value::is_null) {
        return Err(BAD_INPUT);
    }
    let credential: Credential<R> = serde_json::from_value(input).map_err(|_| BAD_INPUT)?;
    if credential.kind != "public-key" {
        return Err(BAD_INPUT);
    }
    if credential.id.0 != credential.raw_id.0 {
        return Err(DENIED);
    }
    Ok(credential)
}

pub(super) fn registration(input: Value) -> Result<RegistrationResponse> {
    let c = read::<Registration>(input)?;
    Ok(RegistrationResponse {
        id: c.id.0,
        attestation_object: c.response.attestation_object.0,
        client_data_json: c.response.client.0,
        transports: c.response.transports,
    })
}

pub(super) fn assertion(input: Value) -> Result<AuthenticationResponse> {
    let c = read::<Assertion>(input)?;
    Ok(AuthenticationResponse {
        id: c.id.0,
        authenticator_data: c.response.authenticator_data.0,
        signature: c.response.signature.0,
        client_data_json: c.response.client.0,
        user_handle: c.response.user_handle.map(|b| b.0),
    })
}
