//! Length-prefixed CBOR codec for libp2p request-response protocols.
//! Frame: 4-byte big-endian length + CBOR payload, capped by
//! `abc_protocol::MAX_FRAME_BYTES` on both read and write.

use abc_protocol::{ProtocolMessage, MAX_FRAME_BYTES};
use futures::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use libp2p::request_response::Codec;
use libp2p::StreamProtocol;
use serde::{de::DeserializeOwned, Serialize};
use std::io;
use std::marker::PhantomData;

#[derive(Clone)]
pub struct CborCodec<Req, Resp> {
    _marker: PhantomData<(Req, Resp)>,
}

impl<Req, Resp> Default for CborCodec<Req, Resp> {
    fn default() -> Self {
        Self {
            _marker: PhantomData,
        }
    }
}

async fn write_frame<W>(io: &mut W, payload: &[u8]) -> io::Result<()>
where
    W: AsyncWrite + Unpin + Send,
{
    if payload.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame exceeds protocol limit",
        ));
    }
    let header = (payload.len() as u32).to_be_bytes();
    io.write_all(&header).await?;
    io.write_all(payload).await?;
    io.flush().await
}

async fn read_frame<R>(io: &mut R) -> io::Result<Vec<u8>>
where
    R: AsyncRead + Unpin + Send,
{
    let mut header = [0u8; 4];
    io.read_exact(&mut header).await?;
    let len = u32::from_be_bytes(header) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame exceeds protocol limit",
        ));
    }
    let mut payload = vec![0u8; len];
    io.read_exact(&mut payload).await?;
    Ok(payload)
}

impl<Req, Resp> Codec for CborCodec<Req, Resp>
where
    Req: Serialize + DeserializeOwned + Send + 'static + ProtocolMessage,
    Resp: Serialize + DeserializeOwned + Send + 'static + ProtocolMessage,
{
    type Protocol = StreamProtocol;
    type Request = Req;
    type Response = Resp;

    async fn read_request<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
    ) -> io::Result<Self::Request>
    where
        T: AsyncRead + Unpin + Send,
    {
        let payload = read_frame(io).await?;
        let request: Self::Request = ciborium::de::from_reader(payload.as_slice())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        request
            .validate()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        Ok(request)
    }

    async fn read_response<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
    ) -> io::Result<Self::Response>
    where
        T: AsyncRead + Unpin + Send,
    {
        let payload = read_frame(io).await?;
        let response: Self::Response = ciborium::de::from_reader(payload.as_slice())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        response
            .validate()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        Ok(response)
    }

    async fn write_request<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
        req: Self::Request,
    ) -> io::Result<()>
    where
        T: AsyncWrite + Unpin + Send,
    {
        let mut payload = Vec::new();
        ciborium::ser::into_writer(&req, &mut payload)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        write_frame(io, &payload).await
    }

    async fn write_response<T>(
        &mut self,
        _protocol: &Self::Protocol,
        io: &mut T,
        res: Self::Response,
    ) -> io::Result<()>
    where
        T: AsyncWrite + Unpin + Send,
    {
        let mut payload = Vec::new();
        ciborium::ser::into_writer(&res, &mut payload)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        write_frame(io, &payload).await
    }
}
