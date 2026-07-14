//! Базовый наследник интерфейса [`Tovar`] — товар в виде параллелограмма
//! (призма с параллелограммом в основании, экструзия по Z).
//!
//! Визуально объект собирается из примитивов Bevy: параллелограмм — из двух
//! `Extrusion<Triangle2d>`, штрих-код — из примитивов `Rectangle`.

use bevy::math::primitives::{Extrusion, Rectangle as RectPrimitive, Triangle2d};
use bevy::prelude::*;

use crate::rng;
use crate::tovar::{Barcode, Face, RigidBody, Tovar};

/// Размер наклейки относительно сторон грани (ширина × высота).
const BARCODE_FRACTION: Vec2 = Vec2::new(0.4, 0.25);
/// Минимальная абсолютная длина стороны наклейки: на грани, где наклейка
/// получилась бы уже, штрих-код не клеится (его нельзя было бы считать).
const MIN_BARCODE_EDGE: f32 = 0.01;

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

        // Штрих-код — на случайной пригодной грани, в случайном месте,
        // но всегда целиком на грани (иначе его нельзя было бы считать).
        let barcode = random_barcode(&faces);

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
        let barcode_normal = barcode.normal;
        // Оси наклейки: тангенс — вдоль первого ребра грани, битангенс —
        // перпендикуляр к нему в плоскости грани.
        let face = &self.faces[barcode.face_index];
        let tangent = (face.vertices[1] - face.vertices[0]).normalize();
        let bitangent = barcode_normal.cross(tangent);
        let label_rotation = Quat::from_mat3(&Mat3::from_cols(tangent, bitangent, barcode_normal));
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

/// Выбирает случайную пригодную грань и случайное положение штрих-кода
/// на ней так, чтобы наклейка лежала на грани целиком.
fn random_barcode(faces: &[Face]) -> Barcode {
    let candidates: Vec<(usize, (Vec3, Vec2))> = faces
        .iter()
        .enumerate()
        .filter_map(|(i, face)| barcode_placement(face).map(|p| (i, p)))
        .collect();

    if candidates.is_empty() {
        // Вырожденный объект: крошечная наклейка в центре первой грани.
        let face = &faces[0];
        return Barcode {
            face_index: 0,
            local_position: face.center(),
            size: Vec2::splat(MIN_BARCODE_EDGE),
            normal: face.normal,
            damage: 0.0,
        };
    }

    let (face_index, (local_position, size)) =
        candidates[rng::range_usize(candidates.len())].clone();
    Barcode {
        face_index,
        local_position,
        size,
        normal: faces[face_index].normal,
        damage: 0.0,
    }
}

/// Случайное положение наклейки на грани-параллелограмме: `None`, если
/// наклейка на этой грани получается слишком маленькой или не помещается.
fn barcode_placement(face: &Face) -> Option<(Vec3, Vec2)> {
    let origin = face.vertices[0];
    let ea = face.vertices[1] - origin;
    let eb = face.vertices[3] - origin;
    let (la, lb) = (ea.length(), eb.length());
    if la < 1e-6 || lb < 1e-6 {
        return None;
    }
    // Синус угла между сторонами — для расстояний до наклонных краёв.
    let sin = ea.cross(eb).length() / (la * lb);
    if sin < 1e-3 {
        return None;
    }

    let size = Vec2::new(la * BARCODE_FRACTION.x, lb * BARCODE_FRACTION.y);
    if size.x < MIN_BARCODE_EDGE || size.y < MIN_BARCODE_EDGE {
        return None;
    }

    // Оси наклейки: t — вдоль первого ребра, b — перпендикуляр в плоскости.
    let t = ea / la;
    let b = face.normal.cross(t);
    let margin = 0.02 * la.min(lb);

    // Опора (полуширина проекции) наклейки на нормали пар краёв грани:
    // края вдоль eb имеют внутриплоскостную нормаль n_a, края вдоль ea — b.
    let n_a = eb.cross(face.normal).normalize();
    let sup_a = size.x / 2.0 * t.dot(n_a).abs() + size.y / 2.0 * b.dot(n_a).abs() + margin;
    let sup_b = size.y / 2.0 + margin;

    // Расстояние от точки с параметрами (u, v) до краёв грани:
    // u·la·sin и (1−u)·la·sin — до краёв вдоль eb, аналогично по v.
    let du = sup_a / (la * sin);
    let dv = sup_b / (lb * sin);
    if du >= 0.5 || dv >= 0.5 {
        return None;
    }

    let u = rng::range_f32(du, 1.0 - du);
    let v = rng::range_f32(dv, 1.0 - dv);
    Some((origin + ea * u + eb * v, size))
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

    fn barcode_mut(&mut self) -> &mut Barcode {
        &mut self.barcode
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
    use crate::tovar::{
        ManipulateConditions, ScanError, BARCODE_FAIL_THRESHOLD, MANIPULATE_DAMAGE_MAX,
        MANIPULATE_DAMAGE_MIN,
    };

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
    fn barcode_lies_fully_on_random_face() {
        rng::reseed(1);
        for _ in 0..200 {
            let t = sample();
            let barcode = t.barcode();
            assert!(barcode.face_index < t.faces().len());
            assert_eq!(barcode.damage, 0.0);

            let face = &t.faces()[barcode.face_index];
            let origin = face.vertices[0];
            let ea = face.vertices[1] - origin;
            let eb = face.vertices[3] - origin;
            let n = ea.cross(eb);

            // Штрих-код в плоскости грани, нормаль совпадает с нормалью грани.
            let d = (barcode.local_position - origin).dot(face.normal);
            assert!(d.abs() < 1e-4);
            assert!((barcode.normal - face.normal).length() < 1e-5);

            // Все четыре угла наклейки — внутри параллелограмма грани.
            let tangent = ea.normalize();
            let bit = face.normal.cross(tangent);
            for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = barcode.local_position
                    + tangent * (sx * barcode.size.x / 2.0)
                    + bit * (sy * barcode.size.y / 2.0);
                let rel = corner - origin;
                let u = rel.cross(eb).dot(n) / n.length_squared();
                let v = ea.cross(rel).dot(n) / n.length_squared();
                assert!((0.0..=1.0).contains(&u), "u={u}");
                assert!((0.0..=1.0).contains(&v), "v={v}");
            }
        }
    }

    #[test]
    fn scan_succeeds_when_barcode_up_and_intact() {
        rng::reseed(2);
        let t = sample();
        let up = Quat::from_rotation_arc(t.barcode().normal, Vec3::Y);
        assert_eq!(t.scan(&Transform::from_rotation(up)), Ok(()));
    }

    #[test]
    fn scan_fails_when_barcode_not_up() {
        rng::reseed(3);
        let t = sample();
        let down = Quat::from_rotation_arc(t.barcode().normal, Vec3::NEG_Y);
        assert_eq!(
            t.scan(&Transform::from_rotation(down)),
            Err(ScanError::BarcodeNotUp)
        );
    }

    #[test]
    fn scan_always_fails_above_damage_threshold() {
        rng::reseed(4);
        let mut t = sample();
        t.barcode_mut().apply_damage(BARCODE_FAIL_THRESHOLD + 0.1);
        let up = Quat::from_rotation_arc(t.barcode().normal, Vec3::Y);
        let transform = Transform::from_rotation(up);
        for _ in 0..200 {
            assert_eq!(t.scan(&transform), Err(ScanError::ReadFailed));
        }
    }

    #[test]
    fn damage_reduces_read_probability() {
        let mut barcode = Barcode {
            face_index: 0,
            local_position: Vec3::ZERO,
            size: Vec2::ONE,
            normal: Vec3::Z,
            damage: 0.0,
        };
        assert!((barcode.read_probability() - 1.0).abs() < 1e-6);
        barcode.apply_damage(BARCODE_FAIL_THRESHOLD / 2.0);
        let p = barcode.read_probability();
        assert!(p > 0.0 && p < 1.0, "{p}");
        barcode.apply_damage(BARCODE_FAIL_THRESHOLD);
        assert_eq!(barcode.read_probability(), 0.0);
    }

    #[test]
    fn manipulate_damages_barcode_in_about_five_percent_of_calls() {
        rng::reseed(12345);
        let mut hits = 0;
        for _ in 0..2000 {
            let mut t = sample();
            t.manipulate(ManipulateConditions {
                axis: Vec3::Y,
                torque: 4.0,
                duration: 1.5,
                max_angular_speed: 6.0,
            });
            let damage = t.barcode().damage;
            if damage > 0.0 {
                hits += 1;
                assert!(
                    (MANIPULATE_DAMAGE_MIN..=MANIPULATE_DAMAGE_MAX).contains(&damage),
                    "{damage}"
                );
            }
        }
        // Ожидание 100 из 2000 (5 %); границы — с большим статистическим запасом.
        assert!((40..=180).contains(&hits), "{hits}");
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
