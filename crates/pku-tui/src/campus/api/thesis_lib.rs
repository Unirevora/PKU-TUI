use crate::campus::api::{drm_lib::DrmView, low_level::thesis_lib::CasLoginData};

use super::*;

impl Client {
    pub async fn thesis_lib(&self, username: &str, password: &str) -> anyhow::Result<ThesisLib> {
        let c = &self.0.http_client;
        let data = c.thesis_lib_login(username, password).await?;

        log::info!("logged in to thesis.lib.pku.edu.cn");

        Ok(ThesisLib {
            client: self.clone(),
            login_data: data,
        })
    }
}

#[derive(Debug)]
pub struct ThesisLib {
    client: Client,
    login_data: CasLoginData,
}

#[derive(Debug)]
pub struct SessionExpired;

impl std::fmt::Display for SessionExpired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("学位论文库会话已过期")
    }
}
impl std::error::Error for SessionExpired {}

fn parse_search(text: &str) -> anyhow::Result<SimpSearchData> {
    let body: low_level::thesis_lib::RespJson<Option<SimpSearchData>> = serde_json::from_str(text)?;
    if body.code == 401 {
        return Err(SessionExpired.into());
    }
    anyhow::ensure!(body.code == 200, "论文库检索返回错误码 {}", body.code);
    body.data.context("论文库未返回检索数据")
}

impl ThesisLib {
    pub async fn search(&self, keyword: &str) -> anyhow::Result<SimpSearchData> {
        let text = self
            .client
            .thesis_lib_simp_search(&self.login_data.token, keyword, 1, 20)
            .await?;
        parse_search(&text)
    }

    pub async fn drm_view(&self, keyid: &str) -> anyhow::Result<DrmView> {
        let fid = self
            .thesis_lib_drm_view(&self.login_data.token, keyid)
            .await?;
        Ok(DrmView {
            client: self.client.clone(),
            fid,
        })
    }
}

impl std::ops::Deref for ThesisLib {
    type Target = Client;

    fn deref(&self) -> &Self::Target {
        &self.client
    }
}

/// One bucket in a facet under [`SimpSearchData::fact`] (`count` / `value` from the API).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct SimpSearchFacetBucket {
    pub count: u64,
    pub value: String,
}

fn optional_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    use serde::Deserialize;
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// A single hit in [`SimpSearchData::array`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct SimpSearchHit {
    #[serde(default, deserialize_with = "optional_text")]
    pub teacher_name: String,
    #[serde(default, deserialize_with = "optional_text")]
    pub degree_year: String,
    #[serde(default, deserialize_with = "optional_text")]
    issubpaper: String,
    #[serde(default, deserialize_with = "optional_text")]
    pub author: String,
    pub title: String,
    #[serde(default, deserialize_with = "optional_text")]
    pub department: String,
    #[serde(default)]
    hitcount: u32,
    #[serde(default, deserialize_with = "optional_text")]
    pub degree_type: String,
    pub keyid: String,
    #[serde(default, deserialize_with = "optional_text")]
    tenantname: String,
}

/// Parsed JSON body of `POST /md/papersearch/simpSearch` (matches the SPA response shape).
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct SimpSearchData {
    returnflag: bool,
    total: u64,
    #[serde(rename = "timedOut")]
    timed_out: bool,
    /// Facet field name → buckets (e.g. `degree_year`, `degree_type`, `tenantname`).
    fact: HashMap<String, Vec<SimpSearchFacetBucket>>,
    curpage: u32,
    array: Vec<SimpSearchHit>,
    #[serde(rename = "searchQuery")]
    search_query: String,
    #[serde(rename = "pageSize")]
    page_size: u32,
    time: u32,
    message: String,
}

impl SimpSearchData {
    pub fn items(&self) -> &[SimpSearchHit] {
        &self.array
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_session_is_distinct_from_invalid_results() {
        assert!(
            parse_search(r#"{"code":401,"data":null}"#)
                .unwrap_err()
                .is::<SessionExpired>()
        );
        assert!(
            !parse_search(r#"{"code":200,"data":null}"#)
                .unwrap_err()
                .is::<SessionExpired>()
        );
    }

    #[test]
    fn sparse_thesis_metadata_keeps_the_whole_page() {
        let hits:Vec<SimpSearchHit>=serde_json::from_str(r#"[{"title":"甲","keyid":"1","teacher_name":null},{"title":"乙","keyid":"2","degree_type":"博士"}]"#).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits[0].degree_type.is_empty());
        assert!(hits[0].teacher_name.is_empty());
        assert_eq!(hits[1].degree_type, "博士");
        assert!(serde_json::from_str::<SimpSearchHit>(r#"{"title":"无标识"}"#).is_err());
    }
}
