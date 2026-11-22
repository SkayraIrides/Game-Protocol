use std::net::SocketAddr;

use super::types::*;
use bevy::prelude::*;

pub(super) struct HandlerContext<'ctx, 'sync, 'peer> {
    pub(super) self_id: &'ctx PeerID,
    pub(super) socket: &'ctx SyncSocket,
    pub(super) peers: &'ctx mut RegisteredPeers,
    pub(super) buf: &'ctx mut [u8],
    pub(super) sync_writer: &'ctx mut MessageWriter<'sync, IncomingSyncMessage>,
    pub(super) peer_writer: &'ctx mut MessageWriter<'peer, OutgoingPeerRequest>,

    pub(super) remote_id: PeerID,
    pub(super) source: SocketAddr,
}

pub(super) fn handle_sync_message(ctx: &mut HandlerContext, sync_message: SyncSnapshot) {
    if let Some(other_id) = ctx.peers.get(&ctx.source) {
        ctx.sync_writer
            .write(IncomingSyncMessage((sync_message, *other_id)));
    } else {
        info!(
            "{}: Received sync message not from registered peer: {}",
            ctx.self_id, ctx.source
        );
    }
}

pub(super) fn handle_join_request(ctx: &mut HandlerContext) {
    if ctx.peers.register(ctx.source, ctx.remote_id) {
        info!(
            "{}: Registered new peer {} as id {}",
            ctx.self_id, ctx.source, ctx.remote_id
        );

        let message = NetworkMessage::JoinResponse(ctx.peers.iter().map(|(a, _)| *a).collect());
        let packet = Packet {
            send_peer_id: ctx.self_id.to_bytes(),
            // Acks are not yet implemented
            seq_num: 0,
            ack_num: 0,
            ack_bits: 0,
            // TODO: figure out the time
            packet_timestamp: 0.0,
            message,
        };

        let len = match oxicode::encode_into_slice(packet, ctx.buf, oxicode::config::standard()) {
            Ok(len) => len,
            Err(e) => {
                warn!("{}: Could not encode join response! {}", ctx.self_id, e);
                return;
            }
        };
        let _res = ctx.socket.send_to(&ctx.buf[..len], ctx.source);
    }
}

pub(super) fn handle_join_response(ctx: &mut HandlerContext, other_peers: Vec<SocketAddr>) {
    if !ctx.peers.register(ctx.source, ctx.remote_id) {
        // This code is entered if the response sender was already known
        // This should not happen but is harmless if it does
    }
    for addr in other_peers.iter() {
        ctx.peer_writer.write(OutgoingPeerRequest::new(*addr));
    }
}
