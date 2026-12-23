use std::io::ErrorKind;

use crate::network::MAX_DELTA;
use crate::network::NetworkForm;
use crate::network::SyncGroup;
use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use uuid::Uuid;

use super::packet_handlers::*;
use super::types::*;

/// Register a new network entity (eiter a new entity or one newly promoted to network entity) so that it is known
pub(super) fn update_id_tracker_add(
    entities: Query<(Entity, &NetworkID), Added<NetworkID>>,
    mut tracker: ResMut<NetworkIDTracker>,
) {
    for (entity, id) in entities.iter() {
        tracker.insert(**id, entity);
    }
}

/// Update the tick counter
pub(super) fn update_tick_counter(mut counter: ResMut<TickCounter>) {
    **counter += 1;
}


/// Reads packets from the socket
pub(super) fn read_packets(
    id: Res<PeerID>,
    socket: Res<SyncSocket>,
    mut peers: ResMut<RegisteredPeers>,
    mut sync_writer: MessageWriter<IncomingSyncMessage>,
    mut peer_writer: MessageWriter<OutgoingPeerRequest>,
) {
    const BUF_SIZE: usize = 1500;
    let mut buf = [0; BUF_SIZE];

    loop {
        // Receive packet
        let (read_len, source) = match socket.recv_from(&mut buf) {
            Ok((len, source)) => (len, source),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                // No more packets to read, we are done
                break;
            }
            Err(e) if e.kind() == ErrorKind::ConnectionReset => {
                // Remote closed, nothing we can do but log and break
                debug!("{}: Connection to remote reset: {}", *id, e);
                break;
            }
            Err(e) => {
                error!(
                    "{}: Something went wrong when receiving packets: {}",
                    *id, e
                );
                // Break to prevent too much busy spinning
                break;
            }
        };

        // Decode to top level Packet
        let packet: Packet = match oxicode::decode_from_slice(&buf[..read_len]) {
            Ok((content, decode_len)) if decode_len == read_len => content,
            Ok((content, _)) => {
                warn!("Bytes received from socket contained misc bits after packet.");
                content
            }
            Err(e) => {
                error!("Could not decode received packet: {}", e);
                continue;
            }
        };

        // Construct handler context
        let mut ctx = super::packet_handlers::HandlerContext {
            self_id: &id,
            socket: &socket,
            peers: &mut peers,
            buf: &mut buf,
            sync_writer: &mut sync_writer,
            peer_writer: &mut peer_writer,
            remote_id: PeerID::from_bytes(packet.send_peer_id),
            source,
        };

        // Handle
        match packet.message {
            NetworkMessage::Sync(sync_message) => {
                handle_sync_message(&mut ctx, sync_message);
            }
            NetworkMessage::JoinRequest => {
                handle_join_request(&mut ctx);
            }
            NetworkMessage::JoinResponse(other_peers) => {
                handle_join_response(&mut ctx, other_peers);
            }
        }
    }
}


pub(super) fn send_packets(
    id: Res<PeerID>,
    time: Res<Time>,
    mut reader: MessageReader<OutgoingSyncMessage>,
    socket: Res<SyncSocket>,
    peers: Res<RegisteredPeers>,
) {
    let mut buf = [0u8; 1024];

    // Batch updates in the future
    // Requires support from packet structure
    // Sequence numbers and acks not yet implemented
    for message in reader.read() {
        let packet = Packet {
            send_peer_id: id.into_bytes(),
            seq_num: 0,
            ack_num: 0,
            ack_bits: 0,
            packet_timestamp: time.elapsed_secs(),
            message: NetworkMessage::Sync((*message).clone()),
        };

        let len = match oxicode::encode_into_slice(packet, &mut buf, oxicode::config::standard()) {
            Ok(len) => len,
            Err(e) => {
                warn!("{}: Could not encode packet! {}", *id, e);
                continue;
            }
        };

        for (addr, _) in peers.iter() {
            let _ = socket.send_to(&buf[..len], addr);
        }
    }
}

pub(super) fn send_peer_request(
    id: Res<PeerID>,
    socket: Res<SyncSocket>,
    mut reader: MessageReader<OutgoingPeerRequest>,
    peers: ResMut<RegisteredPeers>,
) {
    let mut buf = [0u8; 1024];
    for message in reader.read() {
        if message.addr == socket.local_addr().expect("Socket was not bound!") {
            info!("{}: Skipping sending peer request to myself", *id);
            continue;
        }
        if peers.contains_key(&message.addr) {
            info!(
                "{}: Skipping sending peer request to already registered peer ({})",
                *id, message.addr
            );
            continue;
        }

        let packet = Packet {
            send_peer_id: id.into_bytes(),
            seq_num: 0,
            ack_num: 0,
            ack_bits: 0,
            packet_timestamp: 0.0,
            message: NetworkMessage::JoinRequest,
        };
        let len = match oxicode::encode_into_slice(packet, &mut buf, oxicode::config::standard()) {
            Ok(len) => len,
            Err(e) => {
                warn!("{}: Could not encode join request! {}", *id, e);
                continue;
            }
        };
        let _len = match socket.send_to(&buf[..len], message.addr) {
            Ok(len) => len,
            Err(e) => {
                warn!("{}: Could not send join request packet!! {}", *id, e);
                continue;
            }
        };
    }
}

/// Decodes an incoming sync snapshot, calculates the remote estimate, and stores it for future use
pub(super) fn decode_packet<S: SyncGroup, N: NetworkForm<S>, D: Delta<S>>(
    id: Res<PeerID>,
    filter: Res<SyncGroupIdFilter<S>>,
    mut reader: MessageReader<IncomingSyncMessage>,
    mut entities: Query<&mut SyncInfo<S, D>, (With<NetworkID>, With<SyncMarker<S, N>>)>,
    delta_funcs: Res<DeltaFunctions<S, D>>,
    tracker: Res<NetworkIDTracker>,
) {
    for IncomingSyncMessage((msg, peer)) in reader.read() {
        if msg.sync_type != filter.type_id {
            // Not our type
            continue;
        }

        let entity_id = Uuid::from_bytes(msg.entity_id);
        // We do not log invalid entities here because it would spam the log. Invalid entity detection is its own system
        let Some(entity) = tracker.get(&entity_id) else {
            continue;
        };

        // Tries to get the described entity
        let Ok(mut sync) = entities.get_mut(*entity) else {
            continue;
        };

        match oxicode::decode_from_slice::<N>(msg.sync_blob.as_slice()) {
            Ok((content, _)) => {
                if let Some((_, existing_timestamp)) = sync.remote.get(peer) {
                    if msg.sync_timestamp <= *existing_timestamp {
                        // Already have newer or equal snapshot, skip
                        continue;
                    }
                }

                let mut components = content.into();
                // For each delta newer than the snapshot
                for (_, delta) in sync.deltas.iter().filter(|(t, _)| *t > msg.sync_timestamp) {
                    (delta_funcs.add)(&mut components, &delta);
                }
                sync.remote.insert(*peer, (components, msg.sync_timestamp));
            }
            // Could not decode snapshot
            Err(e) => {
                warn!("{}: Could not decode incoming snapshot: {:?}", *id, e);
            }
        };
    }
}

/// Queues a snapshot of local components to be sent over the network
pub(super) fn update_net_sync<S: SyncGroup, N: NetworkForm<S>>(
    _id: Res<PeerID>,
    filter: Res<SyncGroupIdFilter<S>>,
    mut writer: MessageWriter<OutgoingSyncMessage>,
    time: Res<Time>,
    entities: Query<(S, &NetworkID), With<SyncMarker<S, N>>>,
) {
    for (components, net_id) in entities.iter() {
        let Ok(blob) = oxicode::encode_to_vec::<N>(&S::owned_from_readonlyitem(components).into())
        else {
            /*warn!(
                "{}: Could not encode type to blob, component {:?}",
                *id, components
            );*/
            continue;
        };

        writer.write(OutgoingSyncMessage(SyncSnapshot {
            entity_id: net_id.into_bytes(),
            sync_timestamp: time.elapsed_secs(),
            sync_type: filter.type_id,
            sync_blob: blob,
        }));
    }
}

/// Detects and logs any received sync messages for invalid entities
pub(super) fn detect_invalid_sync_id(
    id: Res<PeerID>,
    mut reader: MessageReader<IncomingSyncMessage>,
    tracker: Res<NetworkIDTracker>,
) {
    for IncomingSyncMessage((msg, _source)) in reader.read() {
        let entity_id = Uuid::from_bytes(msg.entity_id);
        if !tracker.contains_key(&entity_id) {
            info!(
                "{}: Received sync message for entity ({}) which does not exist",
                *id, entity_id
            );
        }
    }
}

/// Update remote estimates from local deltas
pub(super) fn update_deltas<S: SyncGroup, D: Delta<S>>(
    mut entities: Query<(S, &mut SyncInfo<S, D>), With<NetworkID>>,
    delta_funcs: Res<DeltaFunctions<S, D>>,
    time: Res<Time>,
) {
    for (components, mut sync) in entities.iter_mut() {
        if let Some(old) = sync.prev_state.as_ref() {
            let delta = (delta_funcs.subtract)(old, &components);

            // Apply delta to remote estimates
            for (_, snapshot) in sync.remote.iter_mut() {
                (delta_funcs.add)(&mut snapshot.0, &delta);
            }

            // Add delta to buffer
            sync.deltas.push_back((time.elapsed_secs(), delta));

            // Prevent the buffer from growing too much
            if sync.deltas.len() > MAX_DELTA {
                sync.deltas.pop_front();
            };
        }
        sync.prev_state = Some(S::owned_from_item(components));
    }
}

#[derive(Resource)]
pub struct DeltaFunctions<S: SyncGroup, Delta> {
    subtract: Box<dyn Send + Sync + Fn(&S::Owned, &<S as QueryData>::Item<'_, '_>) -> Delta>,
    add: Box<dyn Send + Sync + Fn(&mut S::Owned, &Delta)>,
}
