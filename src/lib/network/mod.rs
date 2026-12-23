use std::{
    net::UdpSocket,
    sync::atomic::{AtomicU8, Ordering},
};

use bevy::{
    ecs::{
        component::Mutable,
        query::{IterQueryData, QueryData, ReadOnlyQueryData},
    },
    prelude::*,
};

pub mod types;
use oxicode::{Decode, Encode};
use types::*;
mod systems;
use systems::*;

//use crate::update_deltas;
mod packet_handlers;

/// Trait implemented by all components we can sync across the network
pub trait NetworkComponent:
    Component<Mutability = Mutable> + std::fmt::Debug + Clone + Send + Sync
{
}
impl<C> NetworkComponent for C where
    C: Component<Mutability = Mutable> + std::fmt::Debug + Clone + Send + Sync
{
}

/// Groups of components sent over the network alongside each other
/// Allows for syncing multiple components like a RigidBody and Transform in an energy preserving way
pub trait SyncGroup: Send + Sync + Clone + 'static + QueryData + IterQueryData
//for<'w, 's> Self::Fetch: QueryData<Item<'w, 's> = Self::Fetch>,
//for<'s> Self::Fetch: QueryData<Item<'static, 's> = Self::Fetch>,
//for<'s> Self::FetchMut: QueryData<Item<'static, 's> = Self::FetchMut>,
{
    type ReadOnlyItem<'w, 's>;
    type Owned: Send + Sync;
    
    fn owned_from_readonlyitem(item: <<Self as QueryData>::ReadOnly as QueryData>::Item<'_, '_>) -> Self::Owned;
    fn owned_from_item(item: <Self as QueryData>::Item<'_, '_>) -> Self::Owned;
}
impl<T0> SyncGroup for (&'static T0,)
where
    T0: NetworkComponent,
{
    type ReadOnlyItem<'w, 's> = <<Self as QueryData>::ReadOnly as QueryData>::Item<'w, 's>;
    type Owned = T0;

    fn owned_from_readonlyitem(item: Self::ReadOnlyItem<'_, '_>) -> Self::Owned {
        let (t0,) = item;
        (*t0).clone()
    }
    
    fn owned_from_item(item: <Self as QueryData>::Item<'_, '_>) -> Self::Owned {
        let (t0,) = item;
        (*t0).clone()
    }
}
impl<T0, T1> SyncGroup for (&'static T0, &'static T1)
where
    T0: NetworkComponent,
    T1: NetworkComponent,
{
    type ReadOnlyItem<'w, 's> = <<Self as QueryData>::ReadOnly as QueryData>::Item<'w, 's>;
    type Owned = (T0, T1);

    fn owned_from_readonlyitem(item: Self::ReadOnlyItem<'_, '_>) -> Self::Owned {
        let (t0, t1) = item;
        ((*t0).clone(), (*t1).clone())
    }
    
    fn owned_from_item(item: <Self as QueryData>::Item<'_, '_>) -> Self::Owned {
        let (t0, t1) = item;
        ((*t0).clone(), (*t1).clone())
    }
}
impl<T0, T1, T2> SyncGroup for (&'static T0, &'static T1, &'static T2)
where
    T0: NetworkComponent,
    T1: NetworkComponent,
    T2: NetworkComponent,
{
    type ReadOnlyItem<'w, 's> = <<Self as QueryData>::ReadOnly as QueryData>::Item<'w, 's>;
    type Owned = (T0, T1, T2);

    fn owned_from_readonlyitem(item: Self::ReadOnlyItem<'_, '_>) -> Self::Owned {
        let (t0, t1, t2) = item;
        ((*t0).clone(), (*t1).clone(), (*t2).clone())
    }
    
    fn owned_from_item(item: <Self as QueryData>::Item<'_, '_>) -> Self::Owned {
        let (t0, t1, t2) = item;
        ((*t0).clone(), (*t1).clone(), (*t2).clone())
    }
}
impl<T0, T1, T2, T3> SyncGroup for (&'static T0, &'static T1, &'static T2, &'static T3)
where
    T0: NetworkComponent,
    T1: NetworkComponent,
    T2: NetworkComponent,
    T3: NetworkComponent,
{
    type ReadOnlyItem<'w, 's> = <<Self as QueryData>::ReadOnly as QueryData>::Item<'w, 's>;
    type Owned = (T0, T1, T2, T3);

    fn owned_from_readonlyitem(item: Self::ReadOnlyItem<'_, '_>) -> Self::Owned {
        let (t0, t1, t2, t3) = item;
        ((*t0).clone(), (*t1).clone(), (*t2).clone(), (*t3).clone())
    }
    
    fn owned_from_item(item: <Self as QueryData>::Item<'_, '_>) -> Self::Owned {
        let (t0, t1, t2, t3) = item;
        ((*t0).clone(), (*t1).clone(), (*t2).clone(), (*t3).clone())
    }
}

trait QueryDataAlias: SyncGroup {
    type ReadOnlyItem<'w, 's>;
}

impl<T: SyncGroup> QueryDataAlias for T {
    type ReadOnlyItem<'w, 's> =
        <<T as QueryData>::ReadOnly as QueryData>::Item<'w, 's>;
}

/// Trait for the representation of a component which is actually senc across the network
pub trait NetworkForm<S: SyncGroup>:
    From<S::Owned> + Into<S::Owned> + Encode + Decode + Send + Sync + 'static
{
}

const MAX_DELTA: usize = 20;

pub struct NetworkPlugin {
    port: u16,
    interval: u32,
}
impl Default for NetworkPlugin {
    fn default() -> Self {
        Self {
            port: 7777,
            interval: 1,
        }
    }
}
impl NetworkPlugin {
    pub fn new(port: u16, sync_interval: u32) -> Self {
        if sync_interval == 0 {
            panic!("The network plugins sync interval must be non-zero");
        }
        Self {
            port,
            interval: sync_interval,
        }
    }
}
impl Plugin for NetworkPlugin {
    fn build(&self, app: &mut App) {
        // Setup Socket
        let bind = format!("0.0.0.0:{}", self.port);
        info!("Attempting to bind: {}", bind);
        let socket = match UdpSocket::bind(bind) {
            Ok(listener) => listener,
            Err(e) => panic!("Could not bind UDP socket: {}", e),
        };
        socket
            .set_nonblocking(true)
            .expect("Could not set socket to non-blocking");

        let net_args = NetArgs {
            sync_interval: self.interval,
        };

        // Finish init
        app.insert_resource(SyncSocket { socket })
            .insert_resource(NetworkIDTracker::default())
            .insert_resource(RegisteredPeers::default())
            .insert_resource(TickCounter::default())
            .insert_resource(net_args)
            .add_message::<OutgoingSyncMessage>()
            .add_message::<IncomingSyncMessage>()
            .add_message::<OutgoingPeerRequest>()
            .add_systems(Update, send_peer_request)
            .add_systems(Update, send_packets)
            .add_systems(Update, read_packets)
            .add_systems(Update, update_id_tracker_add)
            .add_systems(PostUpdate, detect_invalid_sync_id)
            .add_systems(FixedPostUpdate, update_tick_counter);
    }
}

static NEXT_TYPE_ID: AtomicU8 = AtomicU8::new(0);
fn next_type_id() -> u8 {
    NEXT_TYPE_ID.fetch_add(1, Ordering::Relaxed)
}

pub trait NetworkAppExt {
    fn register_network_component<S: SyncGroup, N: NetworkForm<S>, D: Delta<S>>(
        &mut self,
    ) -> &mut Self;
}
impl NetworkAppExt for App {
    fn register_network_component<S: SyncGroup, N: NetworkForm<S>, D: Delta<S>>(
        &mut self,
    ) -> &mut Self {
        self.add_systems(PostUpdate, decode_packet::<S, N, D>)
            .add_systems(
                FixedUpdate,
                update_net_sync::<S, N>, /*.run_if(|counter: Res<TickCounter>, args: Res<NetArgs>| {
                                             counter.0 % args.sync_interval == 0
                                         })*/
            )
            .add_systems(FixedPostUpdate, update_deltas::<S, D>)
            .insert_resource(SyncGroupIdFilter::<S>::new(next_type_id()))
    }
}

#[derive(Resource)]
pub struct SyncActive;
