//! Товар-цилиндр: ось вдоль Y, радиус `radius`, высота `height`.
//!
//! Боковая поверхность аппроксимируется квадами-сегментами ([`Face`]),
//! торцы — вписанными квадратами. Штрих-код при создании клеится в случайное
//! место, но всегда так, что его теоретически можно считать:
//! - на боку — дуга наклейки ограничена [`MAX_BARCODE_ARC`], иначе изгиб
//!   поверхности не позволил бы считать код;
//! - на торце (плоскость) — наклейка целиком внутри круга.

use std::f32::consts::TAU;

use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::math::primitives::{Cylinder, Rectangle as RectPrimitive};
use bevy::prelude::*;

use crate::composite::sign_or_zero;
use crate::rng;
use crate::tovar::{Barcode, Face, RigidBody, Tovar, FLAT_REST_MIN_COS};

/// Число сегментов аппроксимации боковой поверхности.
pub const SEGMENTS: usize = 24;

/// Максимальная дуга, которую может занимать штрих-код на боку цилиндра:
/// при большем изгибе код теоретически не считывается.
pub const MAX_BARCODE_ARC: f32 = TAU / 6.0; // 60°

/// Минимальная абсолютная длина стороны наклейки.
const MIN_BARCODE_EDGE: f32 = 0.01;

/// Товар-цилиндр. Центр масс — в начале локальных координат, ось — Y.
#[derive(Component)]
pub struct CylinderTovar {
    radius: f32,
    height: f32,
    mass: f32,
    faces: Vec<Face>,
    barcode: Barcode,
    body: RigidBody,
}

impl CylinderTovar {
    pub fn new(radius: f32, height: f32, mass: f32) -> Self {
        let hy = height / 2.0;
        let point = |angle: f32, y: f32| Vec3::new(radius * angle.cos(), y, radius * angle.sin());

        let mut faces = Vec::with_capacity(SEGMENTS + 2);

        // Торцы (индексы 0 и 1) — вписанные квадраты как аппроксимация круга.
        let deg = |d: f32| d.to_radians();
        faces.push(Face {
            name: "top",
            vertices: [
                point(deg(0.0), hy),
                point(deg(-90.0), hy),
                point(deg(180.0), hy),
                point(deg(90.0), hy),
            ],
            normal: Vec3::Y,
            curved_approximation: false,
        });
        faces.push(Face {
            name: "bottom",
            vertices: [
                point(deg(0.0), -hy),
                point(deg(90.0), -hy),
                point(deg(180.0), -hy),
                point(deg(-90.0), -hy),
            ],
            normal: Vec3::NEG_Y,
            curved_approximation: false,
        });

        // Боковые сегменты (индексы 2..2+SEGMENTS) — многогранная
        // аппроксимация круглой боковой поверхности, не настоящие плоские
        // грани (см. Face::curved_approximation).
        for i in 0..SEGMENTS {
            let a0 = i as f32 / SEGMENTS as f32 * TAU;
            let a1 = (i + 1) as f32 / SEGMENTS as f32 * TAU;
            let am = (a0 + a1) / 2.0;
            faces.push(Face {
                name: "side",
                vertices: [
                    point(a1, -hy),
                    point(a0, -hy),
                    point(a0, hy),
                    point(a1, hy),
                ],
                normal: Vec3::new(am.cos(), 0.0, am.sin()),
                curved_approximation: true,
            });
        }

        let barcode = random_barcode(radius, height);

        Self {
            radius,
            height,
            mass,
            faces,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Создаёт сущность с визуальным представлением из примитивов Bevy:
    /// корпус — примитив `Cylinder`, штрих-код — прямоугольники на поверхности.
    pub fn spawn(
        self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        transform: Transform,
    ) -> Entity {
        let body_material = materials.add(StandardMaterial {
            base_color: Color::srgb(0.55, 0.57, 0.62), // жестяная банка
            perceptual_roughness: 0.4,
            metallic: 0.6,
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
        let radius = self.radius;
        let height = self.height;

        // Оси наклейки: на боку тангенс — по окружности, на торце — любой
        // перпендикуляр к нормали.
        let normal = barcode.normal;
        let tangent = if normal.y.abs() < 0.9 {
            Vec3::Y.cross(normal).normalize()
        } else {
            normal.any_orthonormal_vector()
        };
        let bitangent = normal.cross(tangent);
        let label_rotation = Quat::from_mat3(&Mat3::from_cols(tangent, bitangent, normal));
        let label_pos = barcode.local_position + normal * 0.002;

        let root = commands
            .spawn((self, transform, Visibility::default()))
            .id();

        commands.entity(root).with_children(|parent| {
            parent.spawn((
                Mesh3d(meshes.add(Cylinder::new(radius, height))),
                MeshMaterial3d(body_material),
            ));

            // Штрих-код: белая подложка + чёрные полосы, с небольшим
            // отступом от поверхности по нормали против z-fighting.
            // NotShadowCaster/NotShadowReceiver — иначе тонкая накладка
            // отбрасывает на корпус собственную тень (паразитная полоса
            // на месте кода) и принимает чужую (код гаснет в тени корпуса).
            parent.spawn((
                Mesh3d(meshes.add(RectPrimitive::new(barcode.size.x, barcode.size.y))),
                MeshMaterial3d(label_material),
                Transform::from_translation(label_pos).with_rotation(label_rotation),
                NotShadowCaster,
                NotShadowReceiver,
            ));

            let widths = barcode.bar_widths();
            let stripes = widths.len();
            let stripe_w = barcode.size.x * 0.6 / stripes as f32;
            for (i, frac) in widths.into_iter().enumerate() {
                let t = (i as f32 + 0.5) / stripes as f32 - 0.5;
                let w = stripe_w * frac;
                parent.spawn((
                    Mesh3d(meshes.add(RectPrimitive::new(w, barcode.size.y * 0.75))),
                    MeshMaterial3d(stripe_material.clone()),
                    Transform::from_translation(
                        label_pos
                            + label_rotation * Vec3::new(t * barcode.size.x * 0.85, 0.0, 0.002),
                    )
                    .with_rotation(label_rotation),
                    NotShadowCaster,
                    NotShadowReceiver,
                ));
            }
        });

        root
    }
}

/// Случайное считываемое положение штрих-кода на цилиндре: бок (если он
/// достаточно высокий) либо один из торцов.
fn random_barcode(radius: f32, height: f32) -> Barcode {
    let hy = height / 2.0;
    let side_h = height * 0.5;
    let side_possible = side_h >= MIN_BARCODE_EDGE;

    // Равновероятный выбор: бок / верхний торец / нижний торец.
    let choice = if side_possible {
        rng::range_usize(3)
    } else {
        1 + rng::range_usize(2)
    };

    match choice {
        0 => {
            // Бок: ширина ограничена дугой MAX_BARCODE_ARC, по высоте —
            // целиком на боковой поверхности с отступами.
            let angle = rng::range_f32(0.0, TAU);
            let y_half = hy - side_h / 2.0 - 0.05 * height;
            let y = rng::range_f32(-y_half, y_half);
            let segment = ((angle / TAU * SEGMENTS as f32) as usize).min(SEGMENTS - 1);
            Barcode {
                face_index: 2 + segment,
                local_position: Vec3::new(radius * angle.cos(), y, radius * angle.sin()),
                size: Vec2::new(radius * MAX_BARCODE_ARC, side_h),
                normal: Vec3::new(angle.cos(), 0.0, angle.sin()),
                damage: 0.0,
                code: crate::tovar::random_barcode_value(),
            }
        }
        cap => {
            // Торец: центр наклейки не дальше от оси, чем позволяет её
            // полудиагональ, — наклейка целиком внутри круга.
            let (face_index, y, normal) = if cap == 1 {
                (0, hy, Vec3::Y)
            } else {
                (1, -hy, Vec3::NEG_Y)
            };
            let size = Vec2::new(radius * 0.7, radius * 0.4);
            let max_offset = (radius * 0.95 - size.length() / 2.0).max(0.0);
            let d = rng::range_f32(0.0, max_offset);
            let phi = rng::range_f32(0.0, TAU);
            Barcode {
                face_index,
                local_position: Vec3::new(d * phi.cos(), y, d * phi.sin()),
                size,
                normal,
                damage: 0.0,
                code: crate::tovar::random_barcode_value(),
            }
        }
    }
}

impl Tovar for CylinderTovar {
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

    /// Опорная точка сплошного цилиндра — аналитически, с учётом кривизны
    /// бока (а не по вершинам сегментной аппроксимации).
    fn support(&self, dir: Vec3) -> Vec3 {
        let radial = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero() * self.radius;
        radial + Vec3::Y * (self.height / 2.0 * sign_or_zero(dir.y))
    }

    /// Эталонный манифолд цилиндра — аналитически, как у
    /// цилиндра-примитива составных тел (`Primitive::support_points`):
    /// на торце — 4 точки обода опорного торца (настоящий радиус, а не
    /// вписанный квадрат граней), на боку — два конца контактной
    /// образующей (одна серединная точка не удерживала бы качание вдоль
    /// оси и скакала бы на край торца при малейшем наклоне).
    fn support_points_unfiltered(&self, dir: Vec3) -> Vec<Vec3> {
        let hy = Vec3::Y * (self.height / 2.0);
        if dir.y.abs() < FLAT_REST_MIN_COS {
            let radial = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero() * self.radius;
            return vec![radial - hy, radial + hy];
        }
        let cap = hy * dir.y.signum();
        vec![
            cap + Vec3::X * self.radius,
            cap - Vec3::X * self.radius,
            cap + Vec3::Z * self.radius,
            cap - Vec3::Z * self.radius,
        ]
    }

    /// Сплошной цилиндр: I_y = m·r²/2, I_x = I_z = m·(3r² + h²)/12;
    /// проекция диагонального тензора на ось.
    fn moment_of_inertia(&self, axis: Vec3) -> f32 {
        let r2 = self.radius * self.radius;
        let h2 = self.height * self.height;
        let iy = 0.5 * self.mass * r2;
        let ixz = self.mass * (3.0 * r2 + h2) / 12.0;

        let n = axis.normalize_or_zero();
        (ixz * n.x * n.x + iy * n.y * n.y + ixz * n.z * n.z).max(1e-6)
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
    use crate::tovar::ScanError;

    const RADIUS: f32 = 0.4;
    const HEIGHT: f32 = 1.0;

    fn sample() -> CylinderTovar {
        CylinderTovar::new(RADIUS, HEIGHT, 1.5)
    }

    /// Нормаль штрих-кода хранится в локальных координатах и потому
    /// «приклеена» к объекту: мировая нормаль пересчитывается из текущего
    /// поворота при каждом вызове `scan`, а не запоминается при создании.
    /// Если бы `scan` сравнивал сохранённый вектор с вертикалью напрямую,
    /// вторая проверка (объект докрутился после удара) не сработала бы.
    #[test]
    fn scan_normal_follows_current_rotation() {
        rng::reseed(8);
        // Цилиндр с кодом на боку: локальная нормаль наклейки горизонтальна.
        let t = (0..100)
            .map(|_| sample())
            .find(|c| c.barcode().normal.y.abs() < 0.5)
            .expect("за 100 созданий код должен выпасть на бок");
        let n = t.barcode().normal;

        // Объект повёрнут наклейкой вверх — код виден и читается.
        let up = Transform::from_rotation(Quat::from_rotation_arc(n, Vec3::Y));
        assert_eq!(t.scan(&up), Ok(()));

        // Тот же объект докрутился (например, кувырок после столкновения
        // с полом) ещё на ~115° вокруг мировой оси Z: актуальная мировая
        // нормаль уже не смотрит вверх — скан обязан это заметить.
        let spun = Transform::from_rotation(Quat::from_rotation_z(2.0) * up.rotation);
        assert_eq!(t.scan(&spun), Err(ScanError::BarcodeNotUp));

        // Локальная нормаль при этом не менялась — вращение объекта
        // не «портит» сохранённые данные наклейки.
        assert!((t.barcode().normal - n).length() < 1e-6);
    }

    #[test]
    fn faces_count_and_unit_normals() {
        let t = sample();
        assert_eq!(t.faces().len(), SEGMENTS + 2);
        for face in t.faces() {
            assert!((face.normal.length() - 1.0).abs() < 1e-5, "{}", face.name);
        }
    }

    #[test]
    fn barcode_is_placed_readably() {
        rng::reseed(5);
        for _ in 0..200 {
            let t = sample();
            let barcode = t.barcode();
            assert!(barcode.face_index < t.faces().len());
            assert_eq!(barcode.damage, 0.0);

            let radial = Vec2::new(barcode.local_position.x, barcode.local_position.z).length();
            if barcode.normal.y.abs() > 0.5 {
                // Торец: наклейка целиком внутри круга, на плоскости торца.
                assert!((barcode.local_position.y.abs() - HEIGHT / 2.0).abs() < 1e-5);
                assert!(radial + barcode.size.length() / 2.0 <= RADIUS + 1e-4);
            } else {
                // Бок: точка на поверхности, дуга ограничена, по высоте внутри.
                assert!((radial - RADIUS).abs() < 1e-4);
                assert!(barcode.size.x <= RADIUS * MAX_BARCODE_ARC + 1e-5);
                assert!(barcode.local_position.y.abs() + barcode.size.y / 2.0 <= HEIGHT / 2.0);
                // Нормаль наклейки близка к нормали сегмента-грани.
                let face = &t.faces()[barcode.face_index];
                assert!(barcode.normal.dot(face.normal) > 0.95);
            }
        }
    }

    /// Регрессия: у цилиндра, лежащего ровно на боку, направление «вниз»
    /// строго горизонтально (`dir.y == 0`). Раньше опорная точка бралась
    /// через `f32::signum`, который на нуле возвращает `+1.0`, — и опора
    /// уезжала на верхний торец (`y = +h/2`) вместо середины образующей.
    /// Это завышало глубину проникновения в пол и давало неверное плечо
    /// `r` в импульсной формуле удара.
    #[test]
    fn support_on_exactly_horizontal_dir_stays_on_generatrix() {
        let t = sample();
        for dir in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
            let s = t.support(dir);
            assert!(
                s.y.abs() < 1e-6,
                "опора при горизонтальном {dir:?} уехала на торец: {s:?}"
            );
            // По радиусу опора при этом на боковой поверхности.
            assert!((Vec2::new(s.x, s.z).length() - RADIUS).abs() < 1e-5, "{s:?}");
        }
        // Знак по-прежнему работает, когда он осмыслен.
        assert!((t.support(Vec3::Y).y - HEIGHT / 2.0).abs() < 1e-6);
        assert!((t.support(Vec3::NEG_Y).y + HEIGHT / 2.0).abs() < 1e-6);
    }

    #[test]
    fn inertia_matches_cylinder_formulas() {
        let t = sample();
        let iy = t.moment_of_inertia(Vec3::Y);
        let ix = t.moment_of_inertia(Vec3::X);
        assert!((iy - 0.5 * 1.5 * RADIUS * RADIUS).abs() < 1e-5);
        assert!((ix - 1.5 * (3.0 * RADIUS * RADIUS + HEIGHT * HEIGHT) / 12.0).abs() < 1e-5);
    }

    #[test]
    fn flat_disc_gets_barcode_on_cap() {
        rng::reseed(6);
        for _ in 0..50 {
            let disc = CylinderTovar::new(RADIUS, 1e-3, 0.1);
            // Боковины почти нет — код всегда на торце (плоскости).
            assert!(disc.barcode().normal.y.abs() > 0.9);
        }
    }
}
