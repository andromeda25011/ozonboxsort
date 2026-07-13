//! Базовый наследник интерфейса [`Tovar`] — товар в виде параллелограмма
//! (призма с параллелограммом в основании, экструзия по Z).
//!
//! Визуально объект собирается из примитивов Bevy: параллелограмм — из двух
//! `Extrusion<Triangle2d>`, штрих-код — из примитивов `Rectangle`.

use bevy::math::primitives::{Extrusion, Rectangle as RectPrimitive, Triangle2d};
use bevy::prelude::*;

use crate::tovar::{Barcode, Face, RigidBody, Tovar};

/// Товар-параллелограмм: основание задаётся сторонами `edge_a` и `edge_b`
/// (плоскость XY), толщина `depth` — по оси Z. Центр масс — в начале
/// локальных координат.
#[derive(Component)]
pub struct ParallelogramTovar {
    edge_a: Vec2,
    edge_b: Vec2,
    depth: f32,
    mass: f32,
    faces: Vec<Face>,
    barcode: Barcode,
    body: RigidBody,
}

impl ParallelogramTovar {
    pub fn new(edge_a: Vec2, edge_b: Vec2, depth: f32, mass: f32) -> Self {
        let corners = base_corners(edge_a, edge_b);
        let hz = depth / 2.0;

        // Вершины: [c0..c3] на z = +hz (перед), z = -hz (зад).
        let front: Vec<Vec3> = corners.iter().map(|c| c.extend(hz)).collect();
        let back: Vec<Vec3> = corners.iter().map(|c| c.extend(-hz)).collect();

        // Внешние нормали боковых граней: ребро, повёрнутое на -90° в XY.
        let side_normal = |from: Vec2, to: Vec2| {
            let e = (to - from).normalize_or_zero();
            Vec3::new(e.y, -e.x, 0.0)
        };

        let faces = vec![
            Face {
                name: "front",
                vertices: [front[0], front[1], front[2], front[3]],
                normal: Vec3::Z,
            },
            Face {
                name: "back",
                vertices: [back[3], back[2], back[1], back[0]],
                normal: Vec3::NEG_Z,
            },
            Face {
                name: "bottom",
                vertices: [back[0], back[1], front[1], front[0]],
                normal: side_normal(corners[0], corners[1]),
            },
            Face {
                name: "right",
                vertices: [back[1], back[2], front[2], front[1]],
                normal: side_normal(corners[1], corners[2]),
            },
            Face {
                name: "top",
                vertices: [back[2], back[3], front[3], front[2]],
                normal: side_normal(corners[2], corners[3]),
            },
            Face {
                name: "left",
                vertices: [back[3], back[0], front[0], front[3]],
                normal: side_normal(corners[3], corners[0]),
            },
        ];

        // Штрих-код — на передней грани, чуть ниже центра.
        let front_center = faces[0].center();
        let barcode = Barcode {
            face_index: 0,
            local_position: front_center - Vec3::new(0.0, edge_b.y * 0.22, 0.0),
            size: Vec2::new(edge_a.x * 0.4, edge_b.y * 0.25),
        };

        Self {
            edge_a,
            edge_b,
            depth,
            mass,
            faces,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Создаёт сущность с визуальным представлением из примитивов Bevy:
    /// два треугольных экструдированных примитива образуют параллелограмм,
    /// прямоугольники — штрих-код на грани.
    pub fn spawn(
        self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        transform: Transform,
    ) -> Entity {
        let corners = base_corners(self.edge_a, self.edge_b);
        let tri_a = Triangle2d::new(corners[0], corners[1], corners[2]);
        let tri_b = Triangle2d::new(corners[0], corners[2], corners[3]);

        let box_material = materials.add(StandardMaterial {
            base_color: Color::srgb(0.82, 0.62, 0.38), // картонный
            perceptual_roughness: 0.9,
            ..default()
        });
        let label_material = materials.add(StandardMaterial {
            base_color: Color::srgb(0.95, 0.95, 0.92),
            perceptual_roughness: 0.6,
            ..default()
        });
        let stripe_material = materials.add(StandardMaterial {
            base_color: Color::srgb(0.05, 0.05, 0.05),
            perceptual_roughness: 0.6,
            ..default()
        });

        let barcode = self.barcode.clone();
        let barcode_normal = self.faces[barcode.face_index].normal;
        let depth = self.depth;

        let root = commands
            .spawn((self, transform, Visibility::default()))
            .id();

        commands.entity(root).with_children(|parent| {
            // Корпус: параллелограмм из двух примитивов Extrusion<Triangle2d>.
            for tri in [tri_a, tri_b] {
                parent.spawn((
                    Mesh3d(meshes.add(Extrusion::new(tri, depth))),
                    MeshMaterial3d(box_material.clone()),
                ));
            }

            // Штрих-код: белая подложка + чёрные полосы (примитивы Rectangle),
            // с небольшим отступом от грани по её нормали против z-fighting.
            let label_pos = barcode.local_position + barcode_normal * 0.002;
            let label_rotation = Quat::from_rotation_arc(Vec3::Z, barcode_normal);
            parent.spawn((
                Mesh3d(meshes.add(RectPrimitive::new(barcode.size.x, barcode.size.y))),
                MeshMaterial3d(label_material),
                Transform::from_translation(label_pos).with_rotation(label_rotation),
            ));

            let stripes = 9;
            let stripe_w = barcode.size.x * 0.6 / stripes as f32;
            for i in 0..stripes {
                let t = (i as f32 + 0.5) / stripes as f32 - 0.5;
                // Полосы разной ширины, как у настоящего штрих-кода.
                let w = stripe_w * if i % 3 == 0 { 0.9 } else { 0.5 };
                parent.spawn((
                    Mesh3d(meshes.add(RectPrimitive::new(w, barcode.size.y * 0.75))),
                    MeshMaterial3d(stripe_material.clone()),
                    Transform::from_translation(
                        label_pos
                            + label_rotation * Vec3::new(t * barcode.size.x * 0.85, 0.0, 0.002),
                    )
                    .with_rotation(label_rotation),
                ));
            }
        });

        root
    }
}

/// Углы параллелограмма в XY, центрированные относительно центра масс.
fn base_corners(edge_a: Vec2, edge_b: Vec2) -> [Vec2; 4] {
    let offset = -(edge_a + edge_b) / 2.0;
    [
        offset,
        offset + edge_a,
        offset + edge_a + edge_b,
        offset + edge_b,
    ]
}

impl Tovar for ParallelogramTovar {
    fn faces(&self) -> &[Face] {
        &self.faces
    }

    fn barcode(&self) -> &Barcode {
        &self.barcode
    }

    fn mass(&self) -> f32 {
        self.mass
    }

    /// Приближение: инерция ограничивающего параллелепипеда (AABB вершин),
    /// диагональный тензор, проекция на ось: I(n) = Ix·nx² + Iy·ny² + Iz·nz².
    fn moment_of_inertia(&self, axis: Vec3) -> f32 {
        let mut min = Vec3::MAX;
        let mut max = Vec3::MIN;
        for face in &self.faces {
            for v in face.vertices {
                min = min.min(v);
                max = max.max(v);
            }
        }
        let d = max - min; // габариты
        let m = self.mass / 12.0;
        let ix = m * (d.y * d.y + d.z * d.z);
        let iy = m * (d.x * d.x + d.z * d.z);
        let iz = m * (d.x * d.x + d.y * d.y);

        let n = axis.normalize_or_zero();
        (ix * n.x * n.x + iy * n.y * n.y + iz * n.z * n.z).max(1e-6)
    }

    fn body(&self) -> &RigidBody {
        &self.body
    }

    fn body_mut(&mut self) -> &mut RigidBody {
        &mut self.body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tovar::ManipulateConditions;

    fn sample() -> ParallelogramTovar {
        ParallelogramTovar::new(Vec2::new(1.4, 0.0), Vec2::new(0.5, 0.9), 0.6, 2.0)
    }

    #[test]
    fn has_six_faces_with_unit_normals() {
        let t = sample();
        assert_eq!(t.faces().len(), 6);
        for face in t.faces() {
            assert!((face.normal.length() - 1.0).abs() < 1e-5, "{}", face.name);
        }
    }

    #[test]
    fn barcode_lies_on_front_face() {
        let t = sample();
        let barcode = t.barcode();
        let face = &t.faces()[barcode.face_index];
        // Штрих-код в плоскости грани: проекция на нормаль совпадает с гранью.
        let d = (barcode.local_position - face.center()).dot(face.normal);
        assert!(d.abs() < 1e-5);
    }

    #[test]
    fn noise_gives_impulse_over_mass() {
        let mut t = sample();
        t.noise(Vec3::X * 10.0, 3.0); // направление нормализуется
        let v = t.body().linear_velocity;
        assert!((v - Vec3::X * 1.5).length() < 1e-5, "{v:?}"); // 3 Н·с / 2 кг
    }

    #[test]
    fn manipulate_arms_active_manipulation() {
        let mut t = sample();
        t.manipulate(ManipulateConditions {
            axis: Vec3::Y,
            torque: 4.0,
            duration: 1.5,
            max_angular_speed: 6.0,
        });
        assert!(t.body().active_manipulation.is_some());
    }

    #[test]
    fn inertia_positive_and_axis_dependent() {
        let t = sample();
        let iy = t.moment_of_inertia(Vec3::Y);
        let iz = t.moment_of_inertia(Vec3::Z);
        assert!(iy > 0.0 && iz > 0.0);
        assert!((iy - iz).abs() > 1e-4); // габариты по осям разные
    }
}
