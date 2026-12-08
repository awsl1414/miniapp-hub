#[derive(utoipa::ToSchema)]
#[allow(dead_code)]
pub struct UploadMultipart {
    #[schema(rename = "uploadGrant", max_length = 6144)]
    pub upload_grant: String,
    #[schema(value_type = String, format = Binary)]
    pub file: Vec<u8>,
}
