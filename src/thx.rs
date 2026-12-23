use crate::devices::Result;
use prost::Message;
use std::{fs::File, io::Read, time::Duration};
use tonic::{
    Request,
    client::Grpc,
    codegen::http::uri::PathAndQuery,
    transport::{Channel, Endpoint},
};

const HEADPHONES: &str = "headphones";
const GROUP: &str = "profile_presets";
const RENDER: &str = "render_enabled";
const SPATIAL: &str = "spatial_enabled";
const TIMEOUT: Duration = Duration::from_secs(3);

pub fn supported(product: u16) -> bool {
    matches!(product, 0x1261 | 0x1262)
}

pub enum Command {
    Read,
    Render(bool),
    Spatial(bool),
    Preset(String),
}

pub struct Status {
    pub active: bool,
    pub render: bool,
    pub spatial: bool,
    pub presets: Vec<String>,
    pub selected: String,
}

#[derive(serde::Deserialize)]
struct Connection {
    address: String,
    cert: String,
}

#[derive(Clone, PartialEq, Message)]
struct Empty {}

#[derive(Clone, PartialEq, Message)]
struct EndpointRequest {
    #[prost(string, tag = "1")]
    endpoint: String,
}

#[derive(Clone, PartialEq, Message)]
struct EndpointState {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(bool, tag = "3")]
    active: bool,
}

#[derive(Clone, PartialEq, Message)]
struct PropertyRequest {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(string, tag = "2")]
    endpoint: String,
}

#[derive(Clone, PartialEq, Message)]
struct Property {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(int32, tag = "2")]
    kind: i32,
    #[prost(bool, optional, tag = "5")]
    value: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
struct PropertyWrite {
    #[prost(message, optional, tag = "1")]
    property: Option<Property>,
    #[prost(string, tag = "2")]
    endpoint: String,
}

#[derive(Clone, PartialEq, Message)]
struct Presets {
    #[prost(string, repeated, tag = "1")]
    ids: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
struct Selection {
    #[prost(string, tag = "1")]
    group: String,
    #[prost(string, tag = "2")]
    preset: String,
    #[prost(string, tag = "3")]
    endpoint: String,
}

pub fn run(product: u16, command: Command) -> Result<Status> {
    if !supported(product) {
        return Err("ATK N9 V2 Ultimate 支持 THX".into());
    }
    let path = std::env::var_os("ProgramData").ok_or("ProgramData 文件夹不可用")?;
    let path = std::path::PathBuf::from(path).join("thx/atk_n9v2_ultimate/thx_properties.tcp");
    let mut contents = Vec::new();
    File::open(path)
        .and_then(|file| file.take(131_073).read_to_end(&mut contents))
        .map_err(|_| "请安装并运行 N9 V2 Ultimate 的官方 THX 驱动")?;
    if contents.len() > 131_072 {
        return Err("THX 连接配置文件过大".into());
    }
    let connection = serde_json::from_slice::<Connection>(&contents)
        .map_err(|_| "THX 服务配置无效")?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(async {
        let mut service = connect(connection).await?;
        let before = status(&mut service).await?;
        if matches!(command, Command::Read) {
            return Ok(before);
        }
        if !before.active {
            return Err("THX 服务未找到活动的耳机输出".into());
        }
        match &command {
            Command::Render(on) => set_property(&mut service, RENDER, *on).await?,
            Command::Spatial(on) => {
                if !before.render {
                    set_property(&mut service, RENDER, true).await?;
                }
                if let Err(error) = set_property(&mut service, SPATIAL, *on).await {
                    if !before.render {
                        let _ = set_property(&mut service, RENDER, false).await;
                    }
                    return Err(error);
                }
            }
            Command::Preset(id) => {
                if !before.presets.contains(id) {
                    return Err("THX 预设不可用".into());
                }
                let _: Empty = rpc(
                    &mut service,
                    "SelectPreset",
                    Selection {
                        group: GROUP.into(),
                        preset: id.clone(),
                        endpoint: HEADPHONES.into(),
                    },
                )
                .await?;
            }
            Command::Read => unreachable!(),
        }
        let after = status(&mut service).await?;
        let verified = match command {
            Command::Render(on) => after.render == on,
            Command::Spatial(on) => after.render && after.spatial == on,
            Command::Preset(id) => after.selected == id,
            Command::Read => unreachable!(),
        };
        if !verified {
            return Err("THX 服务返回的设置与设定值不一致".into());
        }
        Ok(after)
    })
}

fn local_address(address: &str) -> Result<(&str, u16)> {
    let (host, port) = address.rsplit_once(':').ok_or("缺少 THX 服务地址")?;
    if !matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
        return Err("THX 服务必须在本机运行".into());
    }
    let port = port
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .ok_or("THX 服务端口无效")?;
    Ok((host.trim_matches(['[', ']']), port))
}

async fn connect(connection: Connection) -> Result<Grpc<Channel>> {
    let (host, port) = local_address(&connection.address)?;
    let addresses = match host {
        "localhost" => vec![
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port)),
        ],
        _ => vec![std::net::SocketAddr::new(
            host.parse().map_err(|_| "THX 地址无效")?,
            port,
        )],
    };
    let host = host.to_owned();
    let cert = native_tls::Certificate::from_pem(connection.cert.as_bytes())
        .map_err(|error| format!("无法读取 THX 证书（{error}）"))?;
    let connector = native_tls::TlsConnector::builder()
        .disable_built_in_roots(true)
        .add_root_certificate(cert)
        .request_alpns(&["h2"])
        .build()
        .map_err(|error| error.to_string())?;
    let connector = tokio_native_tls::TlsConnector::from(connector);
    let service = tower::service_fn(move |_| {
        let host = host.clone();
        let connector = connector.clone();
        let addresses = addresses.clone();
        async move {
            let socket = tokio::net::TcpStream::connect(addresses.as_slice()).await?;
            let socket = connector
                .connect(&host, socket)
                .await
                .map_err(std::io::Error::other)?;
            let negotiated = socket
                .get_ref()
                .negotiated_alpn()
                .map_err(std::io::Error::other)?;
            if negotiated.as_deref() != Some(b"h2") {
                return Err(std::io::Error::other("THX 服务未能协商 HTTP/2"));
            }
            Ok::<_, std::io::Error>(hyper_util::rt::TokioIo::new(socket))
        }
    });
    let channel = Endpoint::from_shared(format!("https://{}", connection.address))
        .map_err(|error| error.to_string())?
        .connect_timeout(TIMEOUT)
        .timeout(TIMEOUT)
        .connect_with_connector(service)
        .await
        .map_err(|error| format!("无法连接 THX 服务（{error}）"))?;
    Ok(Grpc::new(channel).max_decoding_message_size(128 * 1024))
}

async fn rpc<Req, Resp>(service: &mut Grpc<Channel>, method: &str, message: Req) -> Result<Resp>
where
    Req: Message + Send + 'static,
    Resp: Message + Default + Send + 'static,
{
    let path = PathAndQuery::try_from(format!("/thx.proto.ThxAudioProperties/{method}"))
        .map_err(|error| error.to_string())?;
    service.ready().await.map_err(|error| error.to_string())?;
    let mut request = Request::new(message);
    request.set_timeout(TIMEOUT);
    service
        .unary(request, path, tonic_prost::ProstCodec::default())
        .await
        .map(|response| response.into_inner())
        .map_err(|error| format!("THX 服务调用 {method} 失败（{error}）"))
}

async fn property(service: &mut Grpc<Channel>, id: &str) -> Result<bool> {
    let value: Property = rpc(
        service,
        "GetProperty",
        PropertyRequest {
            id: id.into(),
            endpoint: HEADPHONES.into(),
        },
    )
    .await?;
    value
        .value
        .filter(|_| value.kind == 1 && value.id == id)
        .ok_or("THX 服务返回的参数类型无效".into())
}

async fn set_property(service: &mut Grpc<Channel>, id: &str, value: bool) -> Result<()> {
    let _: Empty = rpc(
        service,
        "SetProperty",
        PropertyWrite {
            endpoint: HEADPHONES.into(),
            property: Some(Property {
                id: id.into(),
                kind: 1,
                value: Some(value),
            }),
        },
    )
    .await?;
    Ok(())
}

async fn status(service: &mut Grpc<Channel>) -> Result<Status> {
    let request = || PropertyRequest {
        id: GROUP.into(),
        endpoint: HEADPHONES.into(),
    };
    let endpoint: EndpointState = rpc(
        service,
        "GetEndpoint",
        EndpointRequest {
            endpoint: HEADPHONES.into(),
        },
    )
    .await?;
    if endpoint.id != HEADPHONES {
        return Err("THX 服务未检测到耳机输出".into());
    }
    let render = property(service, RENDER).await?;
    let spatial = property(service, SPATIAL).await?;
    let presets: Presets = rpc(service, "GetPresetList", request()).await?;
    let selected: Selection = rpc(service, "GetSelectedPreset", request()).await?;
    Ok(Status {
        active: endpoint.active,
        render,
        spatial,
        presets: presets.ids,
        selected: selected.preset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_connection_stays_on_loopback() {
        assert_eq!(local_address("[::1]:1937").unwrap(), ("::1", 1937));
        assert!(local_address("localhost.example.com:1937").is_err());
        assert!(local_address("localhost:0").is_err());
    }
}
