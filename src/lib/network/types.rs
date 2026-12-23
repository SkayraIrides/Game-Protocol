use std::{
    collections::VecDeque,
    marker::PhantomData,
    net::{SocketAddr, UdpSocket},
};

use bevy::{platform::collections::HashMap, prelude::*};
use oxicode::{Decode, Encode};
use uuid::Uuid;

use crate::network::{NetworkForm, SyncGroup};

#[derive(Debug, Resource, Clone, Copy, Deref, Hash, PartialEq, Eq)]
/// Identifies a peer on the network (possibly ourself)
pub struct PeerID {
    id: Uuid,
}
impl PeerID {
    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        PeerID {
            id: Uuid::from_bytes(bytes),
        }
    }

    pub fn to_bytes(&self) -> [u8; 16] {
        self.id.as_bytes().clone()
    }
}
impl Default for PeerID {
    fn default() -> Self {
        Self { id: Uuid::new_v4() }
    }
}
impl std::fmt::Display for PeerID {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", &self.id.to_string()[..8])
    }
}

#[derive(Debug, Resource)]
pub(super) struct NetArgs {
    pub(super) sync_interval: u32,
}

#[derive(Debug, Resource)]
pub struct InterpolationParams {
    pub(super) alpha: f32,
}

/// Used as reference tick counter for all systems
#[derive(Debug, Resource, Deref, DerefMut, Default)]
pub(super) struct TickCounter(pub(super) u32);

/// Component containing the ID of an entity which is to be synchronized
#[derive(Debug, Component, Deref)]
pub struct NetworkID {
    id: Uuid,
}
impl NetworkID {
    pub fn new() -> Self {
        NetworkID { id: Uuid::new_v4() }
    }

    // Meant for entities which have the same ID across runs and devices
    pub fn fixed(id: Uuid) -> Self {
        NetworkID { id }
    }
}

#[derive(Debug, Resource, Deref, DerefMut, Default)]
pub(super) struct NetworkIDTracker {
    map: HashMap<Uuid, Entity>,
}

/// Contains information needed for approximation of remote state
#[derive(Debug, Component)]
pub struct SyncInfo<S: SyncGroup, D: Delta<S>> {
    pub(super) prev_state: Option<S::Owned>,
    pub(super) deltas: VecDeque<(f32, D)>,
    pub(super) remote: HashMap<PeerID, (S::Owned, f32)>,
}
impl<S: SyncGroup, D: Delta<S>> SyncInfo<S, D> {
    pub fn new() -> Self {
        SyncInfo {
            prev_state: None,
            deltas: VecDeque::new(),
            remote: HashMap::new(),
        }
    }
}

pub trait Delta<S: SyncGroup>: Send + Sync + 'static {

}

/// Used to mark that an entity has components in SyncGroup to be synced via the NetworkForm
#[derive(Debug, Component)]
pub struct SyncMarker<S: SyncGroup, N: NetworkForm<S>> {
    _s: PhantomData<S>,
    _n: PhantomData<N>,
}

/// The socket used for synchronization
#[derive(Debug, Resource, Deref, DerefMut)]
pub(super) struct SyncSocket {
    pub(super) socket: UdpSocket,
}

/// Registry of all peers
#[derive(Debug, Resource, Default, Deref, DerefMut)]
pub(super) struct RegisteredPeers {
    #[deref]
    peers: HashMap<SocketAddr, PeerID>,
}
impl RegisteredPeers {
    pub(super) fn register(&mut self, addr: SocketAddr, peer_id: PeerID) -> bool {
        if self.peers.contains_key(&addr) {
            return false; // already registered
        }
        self.peers.insert(addr, peer_id);
        true
    }
}

/// Snapshot of one entities state
#[derive(Debug, Clone, Encode, Decode)]
pub(super) struct SyncSnapshot {
    /// Encoded NetworkID
    pub(super) entity_id: [u8; 16],
    /// Game time timestamp of the snapshots creation time
    pub(super) sync_timestamp: f32,
    /// Type ID of the component described by the snapshot
    pub(super) sync_type: u8,
    /// Blob of the snapshot data
    pub(super) sync_blob: Vec<u8>,
}

/// The top level packet
/// All messages sent over the network is a Packet
/// Contains information needed for transport layer services
#[derive(Debug, Encode, Decode)]
pub(super) struct Packet {
    /// PeerID of the peer which created the packet
    pub(super) send_peer_id: [u8; 16],
    /// Sequence number
    pub(super) seq_num: u32,
    /// Highest sequence number received as an ack
    pub(super) ack_num: u32,
    /// Acks for older packets, up to 32 back
    pub(super) ack_bits: u32,
    /// Game time timestamp of packet creation
    pub(super) packet_timestamp: f32,
    /// The message being sent
    pub(super) message: NetworkMessage,
}

/// Describes one message we want to send across the network
/// Contains information needed for application layer services
#[derive(Debug, Encode, Decode)]
pub(super) enum NetworkMessage {
    /// A message containing entity syncrhonization information
    Sync(SyncSnapshot),
    /// Request to join a session
    JoinRequest,
    /// Response to join request
    JoinResponse(Vec<SocketAddr>),
}

/// Struct containing a newly received sync snapshot and from whom
#[derive(Debug, Message, Deref, DerefMut)]
pub(super) struct IncomingSyncMessage(pub(super) (SyncSnapshot, PeerID));

// Wrapper around a sync snapshot to be sent over the network
#[derive(Debug, Message, Deref, DerefMut)]
pub(super) struct OutgoingSyncMessage(pub(super) SyncSnapshot);

#[derive(Debug, Message)]
pub struct OutgoingPeerRequest {
    pub addr: SocketAddr,
}
impl OutgoingPeerRequest {
    pub fn new(addr: SocketAddr) -> Self {
        OutgoingPeerRequest { addr }
    }
}

/// Associates a generic SyncGroup to an ID
#[derive(Debug, Resource, Deref)]
pub(super) struct SyncGroupIdFilter<G: SyncGroup> {
    #[deref]
    pub(super) type_id: u8,
    _marker: PhantomData<G>,
}
impl<G: SyncGroup> SyncGroupIdFilter<G> {
    pub(super) fn new(type_id: u8) -> Self {
        SyncGroupIdFilter {
            type_id,
            _marker: PhantomData::default(),
        }
    }
}
