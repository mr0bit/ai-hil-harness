use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result};
use prost::Message;
use serde_json::{json, Value};
use tonic::client::Grpc;
use tonic::codec::ProstCodec;
use tonic::codegen::http::uri::PathAndQuery;
use tonic::transport::{Channel, Endpoint};

use crate::logic2::{DigitalTriggerEdge, LogicCaptureMode, DEFAULT_DURATION_S};

pub mod proto {
    use std::collections::HashMap;

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct Version {
        #[prost(uint32, tag = "1")]
        pub major: u32,
        #[prost(uint32, tag = "2")]
        pub minor: u32,
        #[prost(uint32, tag = "3")]
        pub patch: u32,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct AppInfo {
        #[prost(message, optional, tag = "1")]
        pub api_version: Option<Version>,
        #[prost(string, tag = "2")]
        pub application_version: String,
        #[prost(uint64, tag = "3")]
        pub launch_pid: u64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct GetAppInfoRequest {}

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct GetAppInfoReply {
        #[prost(message, optional, tag = "1")]
        pub app_info: Option<AppInfo>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct GetDevicesRequest {
        #[prost(bool, tag = "1")]
        pub include_simulation_devices: bool,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct Device {
        #[prost(string, tag = "1")]
        pub device_id: String,
        #[prost(int32, tag = "2")]
        pub device_type: i32,
        #[prost(bool, tag = "3")]
        pub is_simulation: bool,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct GetDevicesReply {
        #[prost(message, repeated, tag = "1")]
        pub devices: Vec<Device>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct LogicChannels {
        #[prost(uint32, repeated, tag = "1")]
        pub digital_channels: Vec<u32>,
        #[prost(uint32, repeated, tag = "2")]
        pub analog_channels: Vec<u32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct CaptureInfo {
        #[prost(uint64, tag = "1")]
        pub capture_id: u64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct GlitchFilterEntry {
        #[prost(uint32, tag = "1")]
        pub channel_index: u32,
        #[prost(double, tag = "2")]
        pub pulse_width_seconds: f64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct LogicDeviceConfiguration {
        #[prost(oneof = "logic_device_configuration::EnabledChannels", tags = "1")]
        pub enabled_channels: Option<logic_device_configuration::EnabledChannels>,
        #[prost(uint32, tag = "2")]
        pub digital_sample_rate: u32,
        #[prost(uint32, tag = "3")]
        pub analog_sample_rate: u32,
        #[prost(double, tag = "4")]
        pub digital_threshold_volts: f64,
        #[prost(message, repeated, tag = "5")]
        pub glitch_filters: Vec<GlitchFilterEntry>,
    }

    pub mod logic_device_configuration {
        #[derive(Clone, PartialEq, ::prost::Oneof)]
        pub enum EnabledChannels {
            #[prost(message, tag = "1")]
            LogicChannels(super::LogicChannels),
        }
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ManualCaptureMode {
        #[prost(double, tag = "1")]
        pub trim_data_seconds: f64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct TimedCaptureMode {
        #[prost(double, tag = "1")]
        pub duration_seconds: f64,
        #[prost(double, tag = "2")]
        pub trim_data_seconds: f64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct DigitalTriggerLinkedChannel {
        #[prost(uint32, tag = "1")]
        pub channel_index: u32,
        #[prost(int32, tag = "2")]
        pub state: i32,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct DigitalTriggerCaptureMode {
        #[prost(int32, tag = "1")]
        pub trigger_type: i32,
        #[prost(double, tag = "2")]
        pub after_trigger_seconds: f64,
        #[prost(double, tag = "3")]
        pub trim_data_seconds: f64,
        #[prost(uint32, tag = "4")]
        pub trigger_channel_index: u32,
        #[prost(double, tag = "5")]
        pub min_pulse_width_seconds: f64,
        #[prost(double, tag = "6")]
        pub max_pulse_width_seconds: f64,
        #[prost(message, repeated, tag = "7")]
        pub linked_channels: Vec<DigitalTriggerLinkedChannel>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct CaptureConfiguration {
        #[prost(uint32, tag = "1")]
        pub buffer_size_megabytes: u32,
        #[prost(oneof = "capture_configuration::CaptureMode", tags = "2, 3, 4")]
        pub capture_mode: Option<capture_configuration::CaptureMode>,
    }

    pub mod capture_configuration {
        #[derive(Clone, PartialEq, ::prost::Oneof)]
        pub enum CaptureMode {
            #[prost(message, tag = "2")]
            ManualCaptureMode(super::ManualCaptureMode),
            #[prost(message, tag = "3")]
            TimedCaptureMode(super::TimedCaptureMode),
            #[prost(message, tag = "4")]
            DigitalCaptureMode(super::DigitalTriggerCaptureMode),
        }
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct StartCaptureRequest {
        #[prost(string, tag = "1")]
        pub device_id: String,
        #[prost(oneof = "start_capture_request::DeviceConfiguration", tags = "2")]
        pub device_configuration: Option<start_capture_request::DeviceConfiguration>,
        #[prost(message, optional, tag = "3")]
        pub capture_configuration: Option<CaptureConfiguration>,
    }

    pub mod start_capture_request {
        #[derive(Clone, PartialEq, ::prost::Oneof)]
        pub enum DeviceConfiguration {
            #[prost(message, tag = "2")]
            LogicDeviceConfiguration(super::LogicDeviceConfiguration),
        }
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct StartCaptureReply {
        #[prost(message, optional, tag = "1")]
        pub capture_info: Option<CaptureInfo>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct StopCaptureRequest {
        #[prost(uint64, tag = "1")]
        pub capture_id: u64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct StopCaptureReply {}

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct WaitCaptureRequest {
        #[prost(uint64, tag = "1")]
        pub capture_id: u64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct WaitCaptureReply {}

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct CloseCaptureRequest {
        #[prost(uint64, tag = "1")]
        pub capture_id: u64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct CloseCaptureReply {}

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct AnalyzerSettingValue {
        #[prost(oneof = "analyzer_setting_value::Value", tags = "1, 2, 3, 4")]
        pub value: Option<analyzer_setting_value::Value>,
    }

    pub mod analyzer_setting_value {
        #[derive(Clone, PartialEq, ::prost::Oneof)]
        pub enum Value {
            #[prost(string, tag = "1")]
            StringValue(String),
            #[prost(int64, tag = "2")]
            Int64Value(i64),
            #[prost(bool, tag = "3")]
            BoolValue(bool),
            #[prost(double, tag = "4")]
            DoubleValue(f64),
        }
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct AddAnalyzerRequest {
        #[prost(uint64, tag = "1")]
        pub capture_id: u64,
        #[prost(string, tag = "2")]
        pub analyzer_name: String,
        #[prost(string, tag = "3")]
        pub analyzer_label: String,
        #[prost(map = "string, message", tag = "4")]
        pub settings: HashMap<String, AnalyzerSettingValue>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct AddAnalyzerReply {
        #[prost(uint64, tag = "1")]
        pub analyzer_id: u64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct RemoveAnalyzerRequest {
        #[prost(uint64, tag = "1")]
        pub capture_id: u64,
        #[prost(uint64, tag = "2")]
        pub analyzer_id: u64,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct RemoveAnalyzerReply {}

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct DataTableAnalyzerConfiguration {
        #[prost(uint64, tag = "1")]
        pub analyzer_id: u64,
        #[prost(int32, tag = "2")]
        pub radix_type: i32,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct DataTableFilter {
        #[prost(string, tag = "1")]
        pub query: String,
        #[prost(string, repeated, tag = "2")]
        pub columns: Vec<String>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ExportDataTableCsvRequest {
        #[prost(uint64, tag = "1")]
        pub capture_id: u64,
        #[prost(string, tag = "2")]
        pub filepath: String,
        #[prost(message, repeated, tag = "3")]
        pub analyzers: Vec<DataTableAnalyzerConfiguration>,
        #[prost(bool, tag = "4")]
        pub iso8601_timestamp: bool,
        #[prost(string, repeated, tag = "5")]
        pub export_columns: Vec<String>,
        #[prost(message, optional, tag = "6")]
        pub filter: Option<DataTableFilter>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ExportDataTableCsvReply {}

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ExportRawDataCsvRequest {
        #[prost(uint64, tag = "1")]
        pub capture_id: u64,
        #[prost(string, tag = "2")]
        pub directory: String,
        #[prost(oneof = "export_raw_data_csv_request::Channels", tags = "3")]
        pub channels: Option<export_raw_data_csv_request::Channels>,
        #[prost(uint64, tag = "4")]
        pub analog_downsample_ratio: u64,
        #[prost(bool, tag = "5")]
        pub iso8601_timestamp: bool,
    }

    pub mod export_raw_data_csv_request {
        #[derive(Clone, PartialEq, ::prost::Oneof)]
        pub enum Channels {
            #[prost(message, tag = "3")]
            LogicChannels(super::LogicChannels),
        }
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ExportRawDataCsvReply {}
}

fn device_type_label(dt: i32) -> &'static str {
    match dt {
        1 => "Logic",
        2 => "Logic 4",
        3 => "Logic 8",
        4 => "Logic 16",
        5 => "Logic Pro 8",
        6 => "Logic Pro 16",
        _ => "Unknown",
    }
}

pub struct Logic2GrpcClient {
    url: String,
    timeout: Duration,
}

impl Logic2GrpcClient {
    pub fn new(url: impl Into<String>) -> Self {
        let raw = url.into();
        let normalized = if let Some(rest) = raw.strip_prefix("grpc://") {
            format!("http://{}", rest)
        } else {
            raw
        };
        Self {
            url: normalized,
            timeout: Duration::from_secs(15),
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    async fn connect(&self) -> Result<Grpc<Channel>> {
        let endpoint = Endpoint::from_shared(self.url.clone())
            .with_context(|| format!("Invalid Logic 2 gRPC URL: {}", self.url))?
            .connect_timeout(Duration::from_secs(3))
            .timeout(self.timeout);
        let channel = endpoint
            .connect()
            .await
            .with_context(|| format!("Failed to connect to Logic 2 gRPC at {}", self.url))?;
        Ok(Grpc::new(channel))
    }

    async fn unary<Req, Resp>(&self, path: &'static str, req: Req) -> Result<Resp>
    where
        Req: Message + 'static,
        Resp: Message + Default + 'static,
    {
        let mut grpc = self.connect().await?;
        grpc.ready()
            .await
            .with_context(|| format!("Logic 2 gRPC channel not ready for {}", path))?;
        let codec = ProstCodec::<Req, Resp>::default();
        let path_pq = PathAndQuery::from_static(path);
        let resp = grpc
            .unary(tonic::Request::new(req), path_pq, codec)
            .await
            .map_err(|s| anyhow::anyhow!("Logic 2 gRPC {} failed ({}): {}", path, s.code(), s.message()))?;
        Ok(resp.into_inner())
    }

    pub async fn get_app_info(&self) -> Result<Value> {
        let reply: proto::GetAppInfoReply = self
            .unary(
                "/saleae.automation.Manager/GetAppInfo",
                proto::GetAppInfoRequest {},
            )
            .await?;
        let info = reply.app_info.unwrap_or_default();
        let ver = info.api_version.unwrap_or_default();
        Ok(json!({
            "application_version": info.application_version,
            "api_version": format!("{}.{}.{}", ver.major, ver.minor, ver.patch),
            "launch_pid": info.launch_pid,
        }))
    }

    pub async fn get_devices(&self, include_simulation_devices: bool) -> Result<Value> {
        let reply: proto::GetDevicesReply = self
            .unary(
                "/saleae.automation.Manager/GetDevices",
                proto::GetDevicesRequest {
                    include_simulation_devices,
                },
            )
            .await?;
        let devices: Vec<Value> = reply
            .devices
            .into_iter()
            .map(|d| {
                json!({
                    "device_id": d.device_id,
                    "device_type": device_type_label(d.device_type),
                    "is_simulation": d.is_simulation,
                })
            })
            .collect();
        Ok(json!({ "devices": devices }))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start_capture(
        &self,
        mode: LogicCaptureMode,
        sample_rate_hz: u64,
        duration_s: Option<f64>,
        digital_channels: &[u8],
        trigger_channel: Option<u8>,
        trigger_edge: Option<DigitalTriggerEdge>,
        device_id: Option<&str>,
    ) -> Result<Value> {
        let channels_u32: Vec<u32> = digital_channels.iter().map(|&c| c as u32).collect();
        let dev_cfg = proto::LogicDeviceConfiguration {
            enabled_channels: Some(proto::logic_device_configuration::EnabledChannels::LogicChannels(
                proto::LogicChannels {
                    digital_channels: channels_u32,
                    analog_channels: vec![],
                },
            )),
            digital_sample_rate: sample_rate_hz.min(u32::MAX as u64) as u32,
            analog_sample_rate: 0,
            digital_threshold_volts: 0.0,
            glitch_filters: vec![],
        };

        let capture_mode = match mode {
            LogicCaptureMode::Timed => proto::capture_configuration::CaptureMode::TimedCaptureMode(
                proto::TimedCaptureMode {
                    duration_seconds: duration_s.unwrap_or(DEFAULT_DURATION_S),
                    trim_data_seconds: 0.0,
                },
            ),
            LogicCaptureMode::Manual => proto::capture_configuration::CaptureMode::ManualCaptureMode(
                proto::ManualCaptureMode {
                    trim_data_seconds: 0.0,
                },
            ),
            LogicCaptureMode::DigitalTrigger => {
                let trig_type = match trigger_edge.unwrap_or(DigitalTriggerEdge::Rising) {
                    DigitalTriggerEdge::Rising => 1,
                    DigitalTriggerEdge::Falling => 2,
                };
                proto::capture_configuration::CaptureMode::DigitalCaptureMode(
                    proto::DigitalTriggerCaptureMode {
                        trigger_type: trig_type,
                        after_trigger_seconds: duration_s.unwrap_or(DEFAULT_DURATION_S),
                        trim_data_seconds: 0.0,
                        trigger_channel_index: trigger_channel.unwrap_or(0) as u32,
                        min_pulse_width_seconds: 0.0,
                        max_pulse_width_seconds: 0.0,
                        linked_channels: vec![],
                    },
                )
            }
        };

        let req = proto::StartCaptureRequest {
            device_id: device_id.unwrap_or("").to_string(),
            device_configuration: Some(
                proto::start_capture_request::DeviceConfiguration::LogicDeviceConfiguration(dev_cfg),
            ),
            capture_configuration: Some(proto::CaptureConfiguration {
                buffer_size_megabytes: 100,
                capture_mode: Some(capture_mode),
            }),
        };

        let reply: proto::StartCaptureReply = self
            .unary("/saleae.automation.Manager/StartCapture", req)
            .await?;
        let cid = reply
            .capture_info
            .map(|c| c.capture_id)
            .ok_or_else(|| anyhow::anyhow!("StartCapture returned empty capture_info"))?;

        Ok(json!({
            "capture_id": cid.to_string(),
            "capture_mode": match mode {
                LogicCaptureMode::Timed => "timed",
                LogicCaptureMode::Manual => "manual",
                LogicCaptureMode::DigitalTrigger => "digital_trigger",
            }
        }))
    }

    pub async fn stop_capture(&self, capture_id: &str) -> Result<Value> {
        let cid: u64 = capture_id
            .parse()
            .with_context(|| format!("Invalid numeric gRPC capture_id '{}'", capture_id))?;
        let _: proto::StopCaptureReply = self
            .unary(
                "/saleae.automation.Manager/StopCapture",
                proto::StopCaptureRequest { capture_id: cid },
            )
            .await?;
        Ok(json!({ "ok": true }))
    }

    pub async fn wait_capture(&self, capture_id: &str) -> Result<Value> {
        let cid: u64 = capture_id
            .parse()
            .with_context(|| format!("Invalid numeric gRPC capture_id '{}'", capture_id))?;
        let _: proto::WaitCaptureReply = self
            .unary(
                "/saleae.automation.Manager/WaitCapture",
                proto::WaitCaptureRequest { capture_id: cid },
            )
            .await?;
        Ok(json!({ "ok": true, "completed": true }))
    }

    pub async fn close_capture(&self, capture_id: &str) -> Result<Value> {
        let cid: u64 = capture_id
            .parse()
            .with_context(|| format!("Invalid numeric gRPC capture_id '{}'", capture_id))?;
        let _: proto::CloseCaptureReply = self
            .unary(
                "/saleae.automation.Manager/CloseCapture",
                proto::CloseCaptureRequest { capture_id: cid },
            )
            .await?;
        Ok(json!({ "ok": true }))
    }

    pub async fn add_analyzer(
        &self,
        capture_id: &str,
        name: &str,
        label: Option<&str>,
        settings: Value,
    ) -> Result<Value> {
        let cid: u64 = capture_id
            .parse()
            .with_context(|| format!("Invalid numeric gRPC capture_id '{}'", capture_id))?;
        let mut setting_map = HashMap::new();
        if let Some(obj) = settings.as_object() {
            for (k, v) in obj {
                let sv = if let Some(s) = v.as_str() {
                    proto::analyzer_setting_value::Value::StringValue(s.to_string())
                } else if let Some(b) = v.as_bool() {
                    proto::analyzer_setting_value::Value::BoolValue(b)
                } else if let Some(i) = v.as_i64() {
                    proto::analyzer_setting_value::Value::Int64Value(i)
                } else if let Some(f) = v.as_f64() {
                    proto::analyzer_setting_value::Value::DoubleValue(f)
                } else {
                    continue;
                };
                setting_map.insert(k.clone(), proto::AnalyzerSettingValue { value: Some(sv) });
            }
        }
        let reply: proto::AddAnalyzerReply = self
            .unary(
                "/saleae.automation.Manager/AddAnalyzer",
                proto::AddAnalyzerRequest {
                    capture_id: cid,
                    analyzer_name: name.to_string(),
                    analyzer_label: label.unwrap_or(name).to_string(),
                    settings: setting_map,
                },
            )
            .await?;
        Ok(json!({ "analyzer_id": reply.analyzer_id.to_string() }))
    }

    pub async fn remove_analyzer(&self, capture_id: &str, analyzer_id: &str) -> Result<Value> {
        let cid: u64 = capture_id
            .parse()
            .with_context(|| format!("Invalid numeric gRPC capture_id '{}'", capture_id))?;
        let aid: u64 = analyzer_id
            .parse()
            .with_context(|| format!("Invalid numeric gRPC analyzer_id '{}'", analyzer_id))?;
        let _: proto::RemoveAnalyzerReply = self
            .unary(
                "/saleae.automation.Manager/RemoveAnalyzer",
                proto::RemoveAnalyzerRequest {
                    capture_id: cid,
                    analyzer_id: aid,
                },
            )
            .await?;
        Ok(json!({ "ok": true }))
    }

    pub async fn export_data_table_csv(
        &self,
        capture_id: &str,
        filepath: &str,
        analyzer_ids: &[String],
    ) -> Result<Value> {
        let cid: u64 = capture_id
            .parse()
            .with_context(|| format!("Invalid numeric gRPC capture_id '{}'", capture_id))?;
        let mut analyzers = Vec::new();
        for aid_str in analyzer_ids {
            let aid: u64 = aid_str
                .parse()
                .with_context(|| format!("Invalid numeric gRPC analyzer_id '{}'", aid_str))?;
            analyzers.push(proto::DataTableAnalyzerConfiguration {
                analyzer_id: aid,
                radix_type: 3, // RADIX_TYPE_HEXADECIMAL
            });
        }
        let _: proto::ExportDataTableCsvReply = self
            .unary(
                "/saleae.automation.Manager/ExportDataTableCsv",
                proto::ExportDataTableCsvRequest {
                    capture_id: cid,
                    filepath: filepath.to_string(),
                    analyzers,
                    iso8601_timestamp: false,
                    export_columns: vec![],
                    filter: None,
                },
            )
            .await?;
        Ok(json!({ "exported": true, "filepath": filepath }))
    }

    pub async fn export_raw_data_csv(
        &self,
        capture_id: &str,
        directory: &str,
        digital_channels: &[u8],
    ) -> Result<Value> {
        let cid: u64 = capture_id
            .parse()
            .with_context(|| format!("Invalid numeric gRPC capture_id '{}'", capture_id))?;
        let channels_u32: Vec<u32> = digital_channels.iter().map(|&c| c as u32).collect();
        let _: proto::ExportRawDataCsvReply = self
            .unary(
                "/saleae.automation.Manager/ExportRawDataCsv",
                proto::ExportRawDataCsvRequest {
                    capture_id: cid,
                    directory: directory.to_string(),
                    channels: Some(proto::export_raw_data_csv_request::Channels::LogicChannels(
                        proto::LogicChannels {
                            digital_channels: channels_u32,
                            analog_channels: vec![],
                        },
                    )),
                    analog_downsample_ratio: 1,
                    iso8601_timestamp: false,
                },
            )
            .await?;
        Ok(json!({ "exported": true, "directory": directory }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;
    use std::future::Future;
    use std::path::Path;
    use std::pin::Pin;
    use std::task::{Context as TaskContext, Poll};
    use tonic::body::BoxBody;
    use tonic::codegen::http::{Request, Response};
    use tonic::server::{Grpc as ServerGrpc, NamedService, UnaryService};

    #[derive(Clone)]
    struct MockSaleaeManager;

    impl NamedService for MockSaleaeManager {
        const NAME: &'static str = "saleae.automation.Manager";
    }

    struct FnSvc<F>(F);
    impl<F, Req, Resp, Fut> UnaryService<Req> for FnSvc<F>
    where
        F: FnMut(tonic::Request<Req>) -> Fut + Send + 'static,
        Fut: Future<Output = std::result::Result<tonic::Response<Resp>, tonic::Status>> + Send + 'static,
    {
        type Response = Resp;
        type Future = Fut;
        fn call(&mut self, req: tonic::Request<Req>) -> Self::Future {
            (self.0)(req)
        }
    }

    impl tonic::codegen::Service<Request<BoxBody>> for MockSaleaeManager {
        type Response = Response<BoxBody>;
        type Error = Infallible;
        type Future = Pin<Box<dyn Future<Output = std::result::Result<Self::Response, Self::Error>> + Send>>;

        fn poll_ready(&mut self, _cx: &mut TaskContext<'_>) -> Poll<std::result::Result<(), Self::Error>> {
            Poll::Ready(Ok(()))
        }

        fn call(&mut self, req: Request<BoxBody>) -> Self::Future {
            let path = req.uri().path().to_string();
            Box::pin(async move {
                let resp = match path.as_str() {
                    "/saleae.automation.Manager/GetAppInfo" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::GetAppInfoReply, proto::GetAppInfoRequest>::default());
                        grpc.unary(
                            FnSvc(|_r: tonic::Request<proto::GetAppInfoRequest>| async {
                                Ok(tonic::Response::new(proto::GetAppInfoReply {
                                    app_info: Some(proto::AppInfo {
                                        api_version: Some(proto::Version { major: 1, minor: 0, patch: 0 }),
                                        application_version: "2.4.51-mock".to_string(),
                                        launch_pid: 4242,
                                    }),
                                }))
                            }),
                            req,
                        )
                        .await
                    }
                    "/saleae.automation.Manager/GetDevices" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::GetDevicesReply, proto::GetDevicesRequest>::default());
                        grpc.unary(
                            FnSvc(|_r: tonic::Request<proto::GetDevicesRequest>| async {
                                Ok(tonic::Response::new(proto::GetDevicesReply {
                                    devices: vec![proto::Device {
                                        device_id: "GRPC-MOCK-8CH".to_string(),
                                        device_type: 3, // DEVICE_TYPE_LOGIC_8
                                        is_simulation: true,
                                    }],
                                }))
                            }),
                            req,
                        )
                        .await
                    }
                    "/saleae.automation.Manager/StartCapture" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::StartCaptureReply, proto::StartCaptureRequest>::default());
                        grpc.unary(
                            FnSvc(|_r: tonic::Request<proto::StartCaptureRequest>| async {
                                Ok(tonic::Response::new(proto::StartCaptureReply {
                                    capture_info: Some(proto::CaptureInfo { capture_id: 99 }),
                                }))
                            }),
                            req,
                        )
                        .await
                    }
                    "/saleae.automation.Manager/WaitCapture" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::WaitCaptureReply, proto::WaitCaptureRequest>::default());
                        grpc.unary(
                            FnSvc(|_r: tonic::Request<proto::WaitCaptureRequest>| async {
                                Ok(tonic::Response::new(proto::WaitCaptureReply {}))
                            }),
                            req,
                        )
                        .await
                    }
                    "/saleae.automation.Manager/StopCapture" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::StopCaptureReply, proto::StopCaptureRequest>::default());
                        grpc.unary(
                            FnSvc(|_r: tonic::Request<proto::StopCaptureRequest>| async {
                                Ok(tonic::Response::new(proto::StopCaptureReply {}))
                            }),
                            req,
                        )
                        .await
                    }
                    "/saleae.automation.Manager/CloseCapture" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::CloseCaptureReply, proto::CloseCaptureRequest>::default());
                        grpc.unary(
                            FnSvc(|_r: tonic::Request<proto::CloseCaptureRequest>| async {
                                Ok(tonic::Response::new(proto::CloseCaptureReply {}))
                            }),
                            req,
                        )
                        .await
                    }
                    "/saleae.automation.Manager/AddAnalyzer" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::AddAnalyzerReply, proto::AddAnalyzerRequest>::default());
                        grpc.unary(
                            FnSvc(|_r: tonic::Request<proto::AddAnalyzerRequest>| async {
                                Ok(tonic::Response::new(proto::AddAnalyzerReply { analyzer_id: 7 }))
                            }),
                            req,
                        )
                        .await
                    }
                    "/saleae.automation.Manager/RemoveAnalyzer" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::RemoveAnalyzerReply, proto::RemoveAnalyzerRequest>::default());
                        grpc.unary(
                            FnSvc(|_r: tonic::Request<proto::RemoveAnalyzerRequest>| async {
                                Ok(tonic::Response::new(proto::RemoveAnalyzerReply {}))
                            }),
                            req,
                        )
                        .await
                    }
                    "/saleae.automation.Manager/ExportDataTableCsv" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::ExportDataTableCsvReply, proto::ExportDataTableCsvRequest>::default());
                        grpc.unary(
                            FnSvc(|r: tonic::Request<proto::ExportDataTableCsvRequest>| async move {
                                let fp = r.into_inner().filepath;
                                std::fs::write(
                                    &fp,
                                    "name,type,start_time,duration,ack,address,read,data\nI2C,start,0.001,0.00001,,,,\nI2C,address,0.00101,0.00002,true,0x48,false,\nI2C,data,0.00103,0.00002,true,,,0x7E\nI2C,stop,0.00105,0.00001,,,,\n",
                                ).unwrap();
                                Ok(tonic::Response::new(proto::ExportDataTableCsvReply {}))
                            }),
                            req,
                        )
                        .await
                    }
                    "/saleae.automation.Manager/ExportRawDataCsv" => {
                        let mut grpc = ServerGrpc::new(ProstCodec::<proto::ExportRawDataCsvReply, proto::ExportRawDataCsvRequest>::default());
                        grpc.unary(
                            FnSvc(|r: tonic::Request<proto::ExportRawDataCsvRequest>| async move {
                                let dir = r.into_inner().directory;
                                std::fs::create_dir_all(&dir).unwrap();
                                std::fs::write(
                                    Path::new(&dir).join("digital.csv"),
                                    "Time [s],Channel 0,Channel 1\n0.000,1,1\n0.001,0,1\n0.002,1,0\n",
                                ).unwrap();
                                Ok(tonic::Response::new(proto::ExportRawDataCsvReply {}))
                            }),
                            req,
                        )
                        .await
                    }
                    _ => Response::builder()
                        .status(404)
                        .body(tonic::body::empty_body())
                        .unwrap(),
                };
                Ok(resp)
            })
        }
    }

    #[tokio::test]
    async fn grpc_client_talks_to_mock_saleae_automation_server() {
        let std_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = std_listener.local_addr().unwrap();
        drop(std_listener);

        tokio::spawn(async move {
            let _ = tonic::transport::Server::builder()
                .add_service(MockSaleaeManager)
                .serve(addr)
                .await;
        });
        tokio::time::sleep(Duration::from_millis(80)).await;

        let client = Logic2GrpcClient::new(format!("http://{}", addr));
        let info = client.get_app_info().await.unwrap();
        assert_eq!(info["application_version"], "2.4.51-mock");
        assert_eq!(info["api_version"], "1.0.0");

        let devs = client.get_devices(true).await.unwrap();
        assert_eq!(devs["devices"][0]["device_id"], "GRPC-MOCK-8CH");
        assert_eq!(devs["devices"][0]["device_type"], "Logic 8");

        let cap = client
            .start_capture(
                LogicCaptureMode::Timed,
                12_000_000,
                Some(0.5),
                &[0, 1],
                None,
                None,
                Some("GRPC-MOCK-8CH"),
            )
            .await
            .unwrap();
        assert_eq!(cap["capture_id"], "99");

        client.wait_capture("99").await.unwrap();
        let ana = client
            .add_analyzer("99", "I2C", Some("I2C"), json!({ "SCL": 0, "SDA": 1 }))
            .await
            .unwrap();
        assert_eq!(ana["analyzer_id"], "7");

        let temp_dir = crate::logic2::make_temp_export_dir("mock_grpc").unwrap();
        let csv_file = temp_dir.join("i2c.csv");
        client
            .export_data_table_csv("99", csv_file.to_str().unwrap(), &["7".to_string()])
            .await
            .unwrap();
        let txs = crate::logic2::parse_i2c_data_table_csv(&std::fs::read_to_string(&csv_file).unwrap()).unwrap();
        assert_eq!(txs.len(), 1);
        assert_eq!(txs[0].data_hex, vec!["0x7E"]);

        let raw_dir = temp_dir.join("raw");
        client
            .export_raw_data_csv("99", raw_dir.to_str().unwrap(), &[0, 1])
            .await
            .unwrap();
        let traces = crate::logic2::parse_raw_digital_csv(
            &std::fs::read_to_string(raw_dir.join("digital.csv")).unwrap(),
            &[(0, "SCL".into()), (1, "SDA".into())],
        )
        .unwrap();
        assert_eq!(traces.len(), 2);

        client.remove_analyzer("99", "7").await.unwrap();
        client.close_capture("99").await.unwrap();
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
