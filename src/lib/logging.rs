use std::{
    fs::{File, create_dir_all},
    io::{BufWriter, Write},
    marker::PhantomData,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use bevy::prelude::*;

pub struct ReplayLogPlugin {
    log_interval: u32,
}
impl ReplayLogPlugin {
    pub fn new(log_interval: u32) -> Self {
        if log_interval == 0 {
            panic!("Log interval must be non-zero");
        }
        Self { log_interval }
    }
}
impl Default for ReplayLogPlugin {
    fn default() -> Self {
        // Default u32 value, 0 doesn't work
        Self { log_interval: 1 }
    }
}
impl Plugin for ReplayLogPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(LogInterval(self.log_interval));
    }
}

pub trait LoggingAppExt {
    fn register_loggable_component<T: Component>(
        &mut self,
        log_path: impl Into<PathBuf>,
        labels: String,
        formatter: Box<dyn Fn(&T) -> String + Send + Sync>,
    ) -> &mut Self;
}
impl LoggingAppExt for App {
    fn register_loggable_component<T: Component>(
        &mut self,
        log_path: impl Into<PathBuf>,
        labels: String,
        formatter: Box<dyn Fn(&T) -> String + Send + Sync>,
    ) -> &mut Self {
        let log_config = LogConfig::<T> {
            log_path: log_path.into(),
            labels,
            formatter,
        };
        let condition = resource_exists::<LoggingActive>.and_then(resource_exists::<LogInterval>);
        self.add_systems(
            FixedUpdate,
            (
                log_component::<T>.run_if(condition.clone()),
                check_missing_lognames::<T>.run_if(condition.clone()),
            ),
        )
        .insert_resource(log_config);
        self
    }
}

#[derive(Resource)]
pub struct LoggingActive;

#[derive(Resource, Deref)]
struct LogInterval(u32);

#[derive(Resource)]
pub struct LogConfig<T> {
    log_path: PathBuf,
    labels: String,
    formatter: Box<dyn Fn(&T) -> String + Send + Sync>,
}

#[derive(Debug, Component, Default)]
pub struct LogMarker<T: Component>(PhantomData<T>);

#[derive(Debug, Component)]
pub struct LogName {
    entity_name: String,
}
impl LogName {
    pub fn new(entity_name: String) -> Self {
        LogName {
            entity_name: entity_name,
        }
    }
}

fn check_missing_lognames<C: Component>(
    entities: Populated<Entity, (With<LogMarker<C>>, Without<LogName>)>,
) {
    warn_once!(
        "{} entities have a LogMarker but have no LogName",
        entities.iter().len()
    );
}

fn log_component<C: Component>(
    interval: Res<LogInterval>,
    config: Res<LogConfig<C>>,
    entities: Query<(&C, &LogName), With<LogMarker<C>>>,
    time: Res<Time>,
    mut log_file: Local<Option<BufWriter<File>>>,
    mut counter: Local<u32>,
    mut exit_reader: MessageReader<AppExit>,
) {
    // Create file if it does not exist
    let log = log_file.get_or_insert_with(|| {
        if let Some(parent) = config.log_path.parent() {
            create_dir_all(parent).expect("Could not ensure existance of log folder");
        }
        let mut log =
            BufWriter::new(File::create(&config.log_path).expect("Could not open log file"));
        write!(
            log,
            "entity_name,{},game_time,call,real_time\n",
            config.labels
        )
        .expect("Write failed!");
        log
    });

    // Return if this frame isn't on the log interval
    if *counter % **interval == 0 {
        // Actually log the component
        // Logs have the entity name, the data logged depending on the component, game time, fixed update invocation, wall time
        for (component, log_info) in entities.iter() {
            let result = writeln!(
                log,
                "{},{},{:.3},{},{}",
                log_info.entity_name,
                (config.formatter)(component),
                time.elapsed_secs(),
                *counter,
                // Comparing against epoch should never fail
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_millis()
            );
            if let Err(e) = result {
                warn!(
                    "Writing to replay log file for component type {} failed, error: {}",
                    std::any::type_name::<C>(),
                    e
                );
            }
        }
    }

    // Flush logs if the app wants to exit
    if exit_reader.read().len() != 0 {
        if let Err(e) = log.flush() {
            error!(
                "Failed to properly flush log for component type {}, error {}",
                std::any::type_name::<C>(),
                e
            )
        }
    }

    *counter += 1;
}
