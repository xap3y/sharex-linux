use std::collections::BTreeMap;
use std::time::Duration;

use curl::easy::{Easy, Form, List};
use gtk::glib;
use serde::{Deserialize, Serialize};

use crate::screen::Result;

pub type Fields = BTreeMap<String, String>;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Host {
    #[serde(alias = "name")]
    pub name: String,
    pub destination_type: String,
    pub request_method: String,
    #[serde(rename = "RequestURL", alias = "url")]
    pub url: String,
    pub parameters: Fields,
    pub headers: Fields,
    pub body: String,
    pub arguments: Fields,
    #[serde(alias = "field")]
    pub file_form_name: String,
    #[serde(rename = "URL", alias = "response_path")]
    pub response: String,
    #[serde(rename = "ThumbnailURL")]
    pub thumbnail: String,
    #[serde(rename = "DeletionURL")]
    pub deletion: String,
    pub error_message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(alias = "header", skip_serializing)]
    header: String,
    #[serde(alias = "value", skip_serializing)]
    value: String,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            name: String::new(),
            destination_type: "ImageUploader".into(),
            request_method: "POST".into(),
            url: String::new(),
            parameters: Fields::new(),
            headers: Fields::new(),
            body: "MultipartFormData".into(),
            arguments: Fields::new(),
            file_form_name: "file".into(),
            response: String::new(),
            thumbnail: String::new(),
            deletion: String::new(),
            error_message: String::new(),
            preset: None,
            header: String::new(),
            value: String::new(),
        }
    }
}

pub struct Uploaded {
    pub url: String,
    pub thumbnail: String,
    pub deletion: String,
}

pub fn web_url(url: &str) -> bool {
    glib::Uri::parse(url, glib::UriFlags::NONE).is_ok_and(|uri| {
        matches!(uri.scheme().as_str(), "http" | "https")
            && uri.host().is_some_and(|host| !host.is_empty())
            && uri.userinfo().is_none()
            && !url.contains(['\r', '\n', '\\', ' '])
    })
}

fn resolve(template: &str, body: &str) -> Result<String> {
    if template == "{response}" || (template.is_empty() && web_url(body)) {
        return Ok(body.to_owned());
    }
    let json: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| "Expected a JSON response. Use {response} for a plain URL.")?;
    let read = |path: &str| -> Result<&str> {
        path.split('.')
            .try_fold(&json, |value, key| {
                if value.is_array() {
                    value.get(key.parse::<usize>().ok()?)
                } else {
                    value.get(key)
                }
            })
            .and_then(|value| value.as_str())
            .ok_or_else(|| format!("Missing JSON string at {path}").into())
    };
    if !template.contains('{') {
        return Ok(read(if template.is_empty() { "url" } else { template })?.to_owned());
    }
    let mut pending = template;
    let mut output = String::new();
    while let Some((literal, rest)) = pending.split_once('{') {
        let (token, tail) = rest.split_once('}').ok_or("Missing closing brace in URL")?;
        let path = token
            .strip_prefix("json:")
            .ok_or("Use {json:data.url} or {response}")?;
        output.push_str(literal);
        output.push_str(read(path)?);
        pending = tail;
    }
    output.push_str(pending);
    Ok(output)
}

impl Host {
    pub fn migrate(&mut self) {
        if !self.header.is_empty() {
            self.headers.insert(
                std::mem::take(&mut self.header),
                std::mem::take(&mut self.value),
            );
        }
    }

    pub fn import(data: &[u8]) -> Result<Self> {
        let mut input: serde_json::Value =
            serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data))?;
        let object = input
            .as_object_mut()
            .ok_or("Expected one ShareX uploader")?;
        object.retain(|_, value| !value.is_null());
        let mut host: Self = serde_json::from_value(input)?;
        host.migrate();
        host.preset = None;
        host.validate()?;
        Ok(host)
    }

    pub fn export(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut host = self.clone();
        host.preset = None;
        for expression in [
            &mut host.response,
            &mut host.thumbnail,
            &mut host.deletion,
            &mut host.error_message,
        ] {
            if !expression.is_empty() && !expression.contains('{') {
                *expression = format!("{{json:{expression}}}");
            }
        }
        let mut profile = serde_json::to_value(host)?;
        profile["Version"] = "21.0.0".into();
        Ok(serde_json::to_vec_pretty(&profile)?)
    }

    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() || !web_url(&self.url) || self.url.contains('#') {
            return Err(
                "Enter a name and a valid HTTP or HTTPS request URL without a fragment.".into(),
            );
        }
        if !self
            .destination_type
            .split(',')
            .any(|kind| matches!(kind.trim(), "ImageUploader" | "FileUploader"))
        {
            return Err("Choose an image or file uploader.".into());
        }
        if !matches!(self.request_method.as_str(), "POST" | "PUT" | "PATCH") {
            return Err("Supported methods are POST, PUT and PATCH.".into());
        }
        match self.body.as_str() {
            "MultipartFormData" => {
                if self.file_form_name.is_empty() || self.file_form_name.contains(['"', '\r', '\n'])
                {
                    return Err("Enter a multipart file form name.".into());
                }
            }
            "Binary" => {}
            _ => return Err("Supported bodies are MultipartFormData and Binary.".into()),
        }
        for (key, value) in &self.headers {
            if key.is_empty()
                || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || value.contains(['\r', '\n', '\0'])
            {
                return Err("Invalid HTTP header.".into());
            }
        }
        if self
            .arguments
            .keys()
            .any(|key| key.contains(['"', '\r', '\n']))
        {
            return Err("Invalid form field name.".into());
        }
        Ok(())
    }

    pub fn parse_response(&self, body: &str) -> Result<Uploaded> {
        let body = body.trim();
        let url = resolve(&self.response, body)?;
        if !web_url(&url) {
            return Err("The result is not an HTTP or HTTPS URL.".into());
        }
        let optional = |template: &str| {
            if template.is_empty() {
                return String::new();
            }
            resolve(template, body)
                .ok()
                .filter(|url| web_url(url))
                .unwrap_or_default()
        };
        Ok(Uploaded {
            url,
            thumbnail: optional(&self.thumbnail),
            deletion: optional(&self.deletion),
        })
    }

    pub fn send(&self, name: &str, png: Vec<u8>) -> Result<Uploaded> {
        self.validate()?;
        let mut client = Easy::new();
        let mut url = self.url.clone();
        for (key, value) in &self.parameters {
            url.push(if url.contains('?') { '&' } else { '?' });
            url.push_str(&client.url_encode(key.as_bytes()));
            url.push('=');
            url.push_str(&client.url_encode(value.as_bytes()));
        }
        client.url(&url)?;
        client.useragent("ShareX/1.0.0")?;
        client.connect_timeout(Duration::from_secs(10))?;
        client.timeout(Duration::from_secs(60))?;
        let mut headers = List::new();
        for (key, value) in &self.headers {
            headers.append(&format!("{key}: {value}"))?;
        }
        if self.body == "Binary" {
            if !self
                .headers
                .keys()
                .any(|key| key.eq_ignore_ascii_case("Content-Type"))
            {
                headers.append("Content-Type: image/png")?;
            }
            client.post_fields_copy(&png)?;
        } else {
            let mut form = Form::new();
            for (key, value) in &self.arguments {
                form.part(key).contents(value.as_bytes()).add()?;
            }
            form.part(&self.file_form_name)
                .buffer(name, png)
                .content_type("image/png")
                .add()?;
            client.httppost(form)?;
        }
        client.http_headers(headers)?;
        client.custom_request(&self.request_method)?;
        let mut response = Vec::new();
        {
            let mut transfer = client.transfer();
            transfer.write_function(|chunk| {
                if response.len() + chunk.len() > 1024 * 1024 {
                    return Ok(0);
                }
                response.extend_from_slice(chunk);
                Ok(chunk.len())
            })?;
            transfer.perform()?;
        }
        let code = client.response_code()?;
        let body = std::str::from_utf8(&response)?.trim();
        if !self.error_message.is_empty()
            && let Ok(message) = resolve(&self.error_message, body)
            && !message.is_empty()
        {
            return Err(message.into());
        }
        if !(200..300).contains(&code) {
            return Err(format!("HTTP {code}").into());
        }
        self.parse_response(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_uploader_survives_migration_and_sharex_export() {
        let legacy = br#"{
            "name": "Local test",
            "url": "https://example.org/upload",
            "field": "photo",
            "header": "X-Demo",
            "value": "test",
            "response_path": "data.url"
        }"#;
        let mut host: Host = serde_json::from_slice(legacy).unwrap();
        host.migrate();

        let exported = host.export().unwrap();
        let upgraded = Host::import(&exported).unwrap();
        assert_eq!(upgraded.file_form_name, "photo");
        assert_eq!(upgraded.headers.get("X-Demo").unwrap(), "test");
        assert_eq!(upgraded.response, "{json:data.url}");
        assert_eq!(
            upgraded
                .parse_response(r#"{"data":{"url":"https://example.org/image.png"}}"#)
                .unwrap()
                .url,
            "https://example.org/image.png"
        );
    }

    #[test]
    fn response_templates_extract_nested_urls_and_reject_non_web_urls() {
        let mut host = Host {
            response: "https://example.org/{json:data.0.name}".into(),
            thumbnail: "{json:data.0.thumbnail}".into(),
            ..Host::default()
        };
        let response =
            r#"{"data":[{"name":"image.png","thumbnail":"https://example.org/thumb.png"}]}"#;
        let result = host.parse_response(response).unwrap();
        assert_eq!(result.url, "https://example.org/image.png");
        assert_eq!(result.thumbnail, "https://example.org/thumb.png");

        host.response = "{response}".into();
        assert!(host.parse_response("file:///etc/passwd").is_err());
    }
}
