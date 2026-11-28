//! Вход и получение списка устройств Bambu Cloud.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::printers::{PrinterError, PrinterService};

const LOGIN: &str = "/v1/user-service/user/login";

/// Сколько попыток ввода кода допускается для одного запроса подтверждения.
const MAX_ATTEMPTS: u8 = 5;

/// Параметры входа или подтверждения активного запроса.
#[derive(Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum CloudInput {
    Login {
        account: String,
        password: String,
        china: bool,
    },
    Verify {
        challenge: String,
        code: String,
    },
}

/// Только открытые данные о найденном устройстве.
#[derive(Debug, Serialize)]
pub struct CloudDevice {
    pub serial: String,
    pub name: String,
    pub model: Option<String>,
}

/// Следующий шаг авторизации.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CloudResult {
    Verify {
        challenge: String,
        method: &'static str,
    },
    Ready {
        account_id: String,
        devices: Vec<CloudDevice>,
    },
}

struct Challenge {
    host: String,
    account: String,
    tfa: Option<String>,
    expires: Instant,
    attempts: u8,
}

/// Временные запросы подтверждения и HTTP-клиент облака.
pub struct CloudLogin {
    client: reqwest::Client,
    global_api: String,
    challenges: Mutex<HashMap<String, Challenge>>,
}

impl std::fmt::Debug for CloudLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloudLogin").finish_non_exhaustive()
    }
}

impl CloudLogin {
    /// Создаёт клиент с ограниченным временем запроса.
    pub fn new() -> Result<Self, PrinterError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(4))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("PrintPilot Studio")
            .build()
            .map_err(|_| PrinterError::Network)?;
        Ok(Self {
            client,
            global_api: "https://api.bambulab.com".into(),
            challenges: Default::default(),
        })
    }

    /// Выполняет один шаг входа и сохраняет токен на уровне аккаунта.
    pub async fn login(
        &self,
        printers: &PrinterService,
        input: CloudInput,
    ) -> Result<CloudResult, PrinterError> {
        let (host, response) = match input {
            CloudInput::Login {
                account,
                password,
                china,
            } => {
                let account = account.trim().to_owned();
                if account.is_empty() || account.len() > 254 || password.len() > 1024 {
                    return Err(PrinterError::Invalid);
                }
                let host = if china {
                    "https://api.bambulab.cn".to_owned()
                } else {
                    self.global_api.clone()
                };
                let response = if password.is_empty() {
                    json!({"loginType": "verifyCode"})
                } else {
                    self.post(
                        &host,
                        LOGIN,
                        json!({"account": account, "password": password}),
                    )
                    .await?
                };
                let tfa = match response["loginType"].as_str() {
                    Some("verifyCode") => {
                        let (path, request) = if account.contains('@') {
                            (
                                "/v1/user-service/user/sendemail/code",
                                json!({"email":account,"type":"codeLogin"}),
                            )
                        } else {
                            (
                                "/v1/user-service/user/sendsmscode",
                                json!({"phone":account,"type":"codeLogin"}),
                            )
                        };
                        self.post(&host, path, request).await?;
                        Some(None)
                    }
                    Some("tfa") => Some(Some(
                        response["tfaKey"]
                            .as_str()
                            .filter(|v| !v.is_empty())
                            .ok_or(PrinterError::Authentication)?
                            .to_owned(),
                    )),
                    _ => None,
                };
                if let Some(tfa) = tfa {
                    let method = if tfa.is_some() {
                        "totp"
                    } else if account.contains('@') {
                        "email"
                    } else {
                        "sms"
                    };
                    let challenge = uuid::Uuid::new_v4().to_string();
                    let now = Instant::now();
                    let mut challenges = self.challenges.lock().await;
                    challenges.retain(|_, value| value.expires > now && value.account != account);
                    if challenges.len() >= 32 {
                        return Err(PrinterError::Invalid);
                    }
                    challenges.insert(
                        challenge.clone(),
                        Challenge {
                            host,
                            account,
                            tfa,
                            expires: now + Duration::from_secs(300),
                            attempts: 0,
                        },
                    );
                    return Ok(CloudResult::Verify { challenge, method });
                }
                (host, response)
            }
            CloudInput::Verify { challenge, code } => {
                if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(PrinterError::Invalid);
                }
                let (host, account, tfa) = {
                    let mut challenges = self.challenges.lock().await;
                    let active = challenges
                        .get_mut(&challenge)
                        .filter(|item| item.expires > Instant::now())
                        .ok_or(PrinterError::Authentication)?;
                    // Шесть неверных попыток — challenge сгорает: иначе код
                    // можно перебирать без ограничений, пока он жив.
                    active.attempts = active.attempts.saturating_add(1);
                    if active.attempts > MAX_ATTEMPTS {
                        challenges.remove(&challenge);
                        return Err(PrinterError::Authentication);
                    }
                    (
                        active.host.clone(),
                        active.account.clone(),
                        active.tfa.clone(),
                    )
                };
                let response = if let Some(key) = tfa {
                    self.verify_totp(&host, key, code).await?
                } else {
                    self.post(&host, LOGIN, json!({"account":account,"code":code}))
                        .await?
                };
                if token(&response).is_some() {
                    self.challenges.lock().await.remove(&challenge);
                }
                (host, response)
            }
        };
        let token = token(&response).ok_or(PrinterError::Authentication)?;
        let claims = token
            .split('.')
            .nth(1)
            .and_then(|v| URL_SAFE_NO_PAD.decode(v).ok())
            .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
            .unwrap_or_default();
        let user = [
            &claims["username"],
            &response["user"]["id"],
            &response["user"]["uid"],
            &claims["uid"],
            &claims["userId"],
            &claims["sub"],
        ]
        .into_iter()
        .find_map(user_id);
        let user = match user {
            Some(user) => user,
            None => {
                let preference = self
                    .client
                    .get(format!("{host}/v1/design-user-service/my/preference"))
                    .bearer_auth(token)
                    .send()
                    .await
                    .map_err(|_| PrinterError::Network)?;
                user_id(&decode(preference).await?["uid"]).ok_or(PrinterError::Authentication)?
            }
        };
        let region = if host.ends_with(".cn") {
            "china"
        } else {
            "global"
        };
        let account_id = format!("{region}:{user}");
        let response = self
            .client
            .get(format!("{host}/v1/iot-service/api/user/bind"))
            .bearer_auth(token)
            .send()
            .await
            .map_err(|_| PrinterError::Network)?;
        let list = decode(response).await?;
        let devices = list["devices"]
            .as_array()
            .ok_or(PrinterError::Network)?
            .iter()
            .filter_map(|device| {
                let serial = device["dev_id"]
                    .as_str()
                    .or_else(|| device["serial"].as_str())?
                    .trim()
                    .to_owned();
                if serial.is_empty() {
                    return None;
                }
                let model = device["dev_product_name"]
                    .as_str()
                    .or_else(|| device["dev_model_name"].as_str())
                    .map(str::to_owned);
                let name = device["name"]
                    .as_str()
                    .filter(|v| !v.trim().is_empty())
                    .unwrap_or(&serial)
                    .to_owned();
                Some(CloudDevice {
                    serial,
                    name,
                    model,
                })
            })
            .collect();
        printers.put_secret(&account_id, token.to_owned()).await?;
        Ok(CloudResult::Ready {
            account_id,
            devices,
        })
    }

    async fn verify_totp(
        &self,
        host: &str,
        key: String,
        code: String,
    ) -> Result<Value, PrinterError> {
        let site = if host.ends_with(".cn") {
            "https://bambulab.cn"
        } else {
            "https://bambulab.com"
        };
        let response = self
            .client
            .get(format!("{site}/api/csrf"))
            .send()
            .await
            .map_err(|_| PrinterError::Network)?;
        let csrf = cookie(&response, "bbl_csrf_token").ok_or(PrinterError::Network)?;
        let response = self
            .client
            .post(format!("{site}/api/sign-in/tfa"))
            .header("cookie", format!("bbl_csrf_token={csrf}"))
            .header("x-bbl-csrf-token", &csrf)
            .json(&json!({"tfaKey":key,"tfaCode":code}))
            .send()
            .await
            .map_err(|_| PrinterError::Network)?;
        let cookie_token = cookie(&response, "token");
        let result = decode(response).await?;
        Ok(match (token(&result), cookie_token) {
            (None, Some(token)) => json!({"accessToken":token}),
            _ => result,
        })
    }

    async fn post(&self, host: &str, path: &str, payload: Value) -> Result<Value, PrinterError> {
        let response = self
            .client
            .post(format!("{host}{path}"))
            .json(&payload)
            .send()
            .await
            .map_err(|_| PrinterError::Network)?;
        decode(response).await
    }
}

fn user_id(value: &Value) -> Option<String> {
    let value = value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|id| id.to_string()))?;
    let value = value.strip_prefix("u_").unwrap_or(&value);
    (!value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'))
    .then(|| value.to_owned())
}

fn token(value: &Value) -> Option<&str> {
    value["accessToken"]
        .as_str()
        .or_else(|| value["token"].as_str())
        .filter(|v| !v.is_empty())
}

async fn decode(response: reqwest::Response) -> Result<Value, PrinterError> {
    if response.status().is_client_error() {
        return Err(PrinterError::Authentication);
    }
    if !response.status().is_success() {
        return Err(PrinterError::Network);
    }
    let bytes = response.bytes().await.map_err(|_| PrinterError::Network)?;
    serde_json::from_slice(&bytes).or_else(|_| {
        if bytes.is_empty() {
            Ok(Value::Null)
        } else {
            Err(PrinterError::Network)
        }
    })
}

fn cookie(response: &reqwest::Response, name: &str) -> Option<String> {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .find_map(|value| {
            let (key, value) = value.to_str().ok()?.split(';').next()?.split_once('=')?;
            (key == name && !value.is_empty()).then(|| value.to_owned())
        })
}

impl std::fmt::Debug for CloudInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("CloudInput").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::{get, post},
    };
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn email_challenge_handles_auth_errors_and_filters_device_secrets() {
        keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
        let endpoint = listener.local_addr().expect("address");
        let router = Router::new()
            .route(LOGIN, post(|Json(input): Json<Value>| async move {
                match (input["password"].as_str(), input["code"].as_str()) {
                    (Some("password"), _) => (StatusCode::OK, Json(json!({"loginType":"verifyCode"}))),
                    (_, Some("123456")) => (StatusCode::OK, Json(json!({"accessToken":"cloud-test-token","user":{"id":42}}))),
                    _ => (StatusCode::UNAUTHORIZED, Json(json!({"message":"rejected"}))),
                }
            }))
            .route("/v1/user-service/user/sendemail/code", post(|Json(input): Json<Value>| async move {
                assert_eq!(input["email"], "test@example.com");
                assert_eq!(input["type"], "codeLogin");
                StatusCode::NO_CONTENT
            }))
            .route("/v1/iot-service/api/user/bind", get(|headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], "Bearer cloud-test-token");
                Json(json!({"devices":[{"dev_id":"TEST", "name":"Printer", "dev_model_name":"P1S", "dev_access_code":"local-secret"}]}))
            }));
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.expect("mock server");
        });
        let mut cloud = CloudLogin::new().expect("client");
        cloud.global_api = format!("http://{endpoint}");
        let db = tempfile::tempdir().expect("temporary directory");
        let pool = pp_store::connect(&db.path().join("test.sqlite3"))
            .await
            .expect("db");
        pp_store::migrate(&pool).await.expect("migrate");
        let printers = PrinterService::start(
            pool,
            "printer-test".into(),
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect("service");
        let login = |password: &str| CloudInput::Login {
            account: "test@example.com".into(),
            password: password.into(),
            china: false,
        };
        assert!(matches!(
            cloud.login(&printers, login("wrong")).await,
            Err(PrinterError::Authentication)
        ));
        let CloudResult::Verify { challenge, method } = cloud
            .login(&printers, login("password"))
            .await
            .expect("challenge")
        else {
            panic!("expected verification");
        };
        assert_eq!(method, "email");
        let code = |value: &str| CloudInput::Verify {
            challenge: challenge.clone(),
            code: value.into(),
        };
        assert!(matches!(
            cloud.login(&printers, code("000000")).await,
            Err(PrinterError::Authentication)
        ));
        let result = cloud
            .login(&printers, code("123456"))
            .await
            .expect("verified");
        let result = serde_json::to_value(result).expect("public response");
        assert_eq!(result["account_id"], "global:42");
        assert_eq!(result["devices"][0]["serial"], "TEST");
        assert!(!result.to_string().contains("cloud-test-token"));
        assert!(!result.to_string().contains("local-secret"));
        assert!(matches!(
            cloud.login(&printers, code("123456")).await,
            Err(PrinterError::Authentication)
        ));

        // Шесть неверных кодов сжигают запрос подтверждения: даже верный код
        // после этого не принимается, иначе шестизначный код можно перебрать.
        let CloudResult::Verify { challenge, .. } = cloud
            .login(&printers, login("password"))
            .await
            .expect("second challenge")
        else {
            panic!("expected verification");
        };
        for _ in 0..6 {
            assert!(matches!(
                cloud
                    .login(
                        &printers,
                        CloudInput::Verify {
                            challenge: challenge.clone(),
                            code: "000000".into()
                        }
                    )
                    .await,
                Err(PrinterError::Authentication)
            ));
        }
        assert!(matches!(
            cloud
                .login(
                    &printers,
                    CloudInput::Verify {
                        challenge,
                        code: "123456".into()
                    }
                )
                .await,
            Err(PrinterError::Authentication)
        ));
        printers.shutdown().await;
        server.abort();
    }
}
