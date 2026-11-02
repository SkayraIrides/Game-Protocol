use std::{
    fs::{File, create_dir_all},
    io::{BufWriter, Write},
    marker::PhantomData,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use bevy::prelude::*;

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
            log_interval: 1,
            log_path: log_path.into(),
            labels,
            formatter,
        };
        self.add_systems(
            FixedUpdate,
            (
                log_component::<T>.run_if(resource_exists::<LoggingActive>),
                check_missing_lognames::<T>.run_if(resource_exists::<LoggingActive>),
            ),
        )
        .insert_resource(log_config);
        self
    }
}

#[derive(Resource)]
pub struct LoggingActive;

#[derive(Resource)]
pub struct LogConfig<T> {
    log_interval: u32,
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
    entities: Query<Entity, (With<LogMarker<C>>, Without<LogName>)>,
) {
    if entities.iter().len() != 0 {
        warn_once!("Some entities have a LogMarker but have no LogName");
    }
}

fn log_component<C: Component>(
    config: Res<LogConfig<C>>,
    entities: Query<(&C, &LogName), With<LogMarker<C>>>,
    time: Res<Time>,
    mut log_file: Local<Option<BufWriter<File>>>,
    mut counter: Local<u32>,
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
            "entity_name,{},game_time,call, real_time\n",
            config.labels.clone()
        )
        .expect("Write failed!");
        log
    });

    // Return if this frame isn't on the log interval
    if *counter % config.log_interval != 0 {
        *counter += 1;
        return;
    }

    // Actually log the component
    // Logs have the entity name, the data logged depending on the component, game time, fixed update invocation, wall time
    for (component, log_info) in entities.iter() {
        writeln!(
            log,
            "{},{},{:.3},{},{}",
            log_info.entity_name,
            (config.formatter)(component),
            time.elapsed_secs(),
            *counter,
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        )
        .expect("Write failed!");
    }

    *counter += 1;
}
