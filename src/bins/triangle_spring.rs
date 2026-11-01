use bevy::prelude::*;
use lib::orbit_camera::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, OrbitCameraPlugin))
        .add_systems(FixedUpdate, update_mass)
        .add_systems(Startup, setup.spawn())
        .run();
}

#[derive(Debug, Component, Clone, Default)]
struct Mass {
    velocity: Vec3,
    mass: f32,
}

#[derive(Debug, Component, Clone, Default)]
struct Anchor {
    strength: f32,
    desired_length: f32,
}

fn setup() -> impl SceneList {
    bsn_list! {
        #Light
        PointLight {
            shadow_maps_enabled: true,
        }
        Transform::from_xyz(4.0, 8.0, 4.0)
        --

        #CameraController
        @orbit_camera()
        CameraController { pan_speed: 5.0 }
        --

        #AnchorA
        @anchor()
        Transform::from_xyz(0.0, 0.0, 3.0_f32.sqrt() * 10.0)
        --

        #AnchorB
        @anchor()
        Transform::from_xyz(-1.0 * 10.0, 0.0, 0.0)
        --

        #AnchorC
        @anchor()
        Transform::from_xyz(1.0 * 10.0, 0.0, 0.0)
        --
        
        #Mass
        Mass {
            mass: 1.0
        }
        Transform::from_xyz(0.0, 0.0, 0.0)
        Mesh3d(asset_value(Sphere::new(0.5)))
        MeshMaterial3d::<StandardMaterial>(asset_value(Color::hsv(0.5, 0.8, 0.5)))
    }
}

fn anchor() -> impl Scene {
    bsn! {
        Anchor {
            strength: 1.0,
            desired_length: 1.0
        }
        Mesh3d(asset_value(Sphere::new(0.5)))
        MeshMaterial3d::<StandardMaterial>(asset_value(Color::hsv(0.0, 0.8, 0.5)))
    }
}

fn update_mass(
    mut masses: Query<(&mut Mass, &mut Transform), Without<Anchor>>,
    anchors: Query<(&Transform, &Anchor), Without<Mass>>,
    time: Res<Time>,
) {

    // Helper lambda for calculating force
    let force = |pos: Vec3| {
        anchors
            .iter()
            .map(|(t, a)| {
                let dir = pos - t.translation;
                let length = dir.length();
                let displacement = a.desired_length - length;
                // If we happen to be exactly on an anchor point, just skip it
                // Calculating in which distance the force should be is difficult
                dir.normalize_or_zero() * displacement * a.strength
            })
            .sum::<Vec3>()
    };

    // Actually update state
    for (mut mass, mut transform) in masses.iter_mut() {
        // Using velocity-verlet integration
        mass.velocity =
            mass.velocity + 0.5 * time.delta_secs() * force(transform.translation) / mass.mass;
        transform.translation += time.delta_secs() * mass.velocity;
        mass.velocity =
            mass.velocity + 0.5 * time.delta_secs() * force(transform.translation) / mass.mass;
    }
}