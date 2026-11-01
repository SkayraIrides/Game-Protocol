use std::f32::consts::PI;

use bevy::{input::mouse::MouseWheel, prelude::*};

pub struct OrbitCameraPlugin;

impl Plugin for OrbitCameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, control_camera);
    }
}

#[derive(Component, Clone)]
pub struct CameraController {
    pub pan_speed: f32,
    pub rotate_speed: f32,
    pub zoom_speed: f32,
}

#[derive(Component, Default, Clone)]
struct OrbitCamera;

impl Default for CameraController {
    fn default() -> Self {
        Self {
            // Length / second
            pan_speed: 1.0,
            // Rotations / second
            rotate_speed: 1.0,
            // Scroll tick percentage change
            zoom_speed: 0.2,
        }
    }
}

pub fn orbit_camera() -> impl Scene {
    bsn! {
        #CameraController
        Transform::from_xyz(0.0, 0.0, 0.0)
        CameraController
        Children [
            #Camera
            Camera3d
            OrbitCamera
            Transform::from_xyz(0.0, 4.5, 9.0).looking_at(Vec3::ZERO, Vec3::Y)
        ]
    }
}

fn control_camera(
    mut controllers: Query<(&CameraController, &mut Transform, &Children), Without<OrbitCamera>>,
    mut cameras: Query<(Entity, &mut Transform), With<OrbitCamera>>,
    mut mouse_wheel: MessageReader<MouseWheel>,
    input: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
) {
    for (controller, mut transform, children) in controllers.iter_mut() {
        // Panning
        let mut diff = Vec3::ZERO;
        
        let pan = controller.pan_speed * time.delta_secs();
        if input.pressed(KeyCode::KeyW) {
            diff += Vec3::NEG_Z * pan;
        }
        if input.pressed(KeyCode::KeyA) {
            diff += Vec3::NEG_X * pan;
        }
        if input.pressed(KeyCode::KeyS) {
            diff += Vec3::Z * pan;
        }
        if input.pressed(KeyCode::KeyD) {
            diff += Vec3::X * pan;
        }

        // Transform from local to world space
        diff = transform.local_x() * diff.x + transform.local_z() * diff.z;
        transform.translation += diff;
        
        // Orbit
        
        let rotate = 2.0 * PI * controller.rotate_speed * time.delta_secs();
        if input.pressed(KeyCode::KeyQ) {
            transform.rotate(Quat::from_axis_angle(Vec3::Y, -rotate));
        }
        if input.pressed(KeyCode::KeyE) {
            transform.rotate(Quat::from_axis_angle(Vec3::Y, rotate));
        }
        
        // Zoom

        let base = 1.0 + controller.zoom_speed;
        let scroll: f32 = mouse_wheel.read().map(|wheel| wheel.y).sum();

        if scroll != 0.0 {
            for (e, mut child) in cameras.iter_mut() {
                if children.contains(&e) {
                    child.translation *= base.powf(-scroll);
                }
            }
        }
    }
}
