//! Товар-тубус: почтовый тубус для постеров и чертежей — длинный
//! цилиндр-корпус и две заглушки большего радиуса на торцах.
//!
//! ```text
//!   ▐█▌════════════▐█▌
//!    ↑      ↑       ↑
//! заглушка корпус заглушка   (ось — Y, заглушки шире корпуса)
//! ```
//!
//! Заглушки шире корпуса, поэтому лёжа на боку тубус опирается на пол
//! **ободами заглушек**, а корпус (и наклейка на нём) пола не касается —
//! геометрически это гантель с очень тонкими «дисками». Почти вся длина —
//! корпус, поэтому поперечный момент инерции (с переносом по Штейнеру)
//! во много раз больше осевого.
//!
//! Размещение штрих-кода: наклейка клеится на **бок корпуса** в
//! случайном месте, с ограничением дуги
//! ([`crate::cylinder::MAX_BARCODE_ARC`]) — сильнее изогнутый код не
//! считать. Заглушки для кода слишком узкие.

use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::composite::{spawn_composite_visual, cylinder_side_barcode, CompositeBody, Primitive};
use crate::rng;
use crate::tovar::{Barcode, Face, RigidBody, Tovar};

/// Товар-тубус. Центр масс — в начале локальных координат, ось — Y.
#[derive(Component)]
pub struct TubusTovar {
    shape: CompositeBody,
    barcode: Barcode,
    body: RigidBody,
}

impl TubusTovar {
    /// `body_radius`/`body_length` — корпус-цилиндр, `cap_radius`/
    /// `cap_thickness` — заглушки на торцах (радиус должен быть больше
    /// радиуса корпуса, иначе тубус ляжет на корпус), `mass` — общая масса.
    pub fn new(
        body_radius: f32,
        body_length: f32,
        cap_radius: f32,
        cap_thickness: f32,
        mass: f32,
    ) -> Self {
        let cap_y = body_length / 2.0 + cap_thickness / 2.0;
        let shape = CompositeBody::new(
            mass,
            vec![
                (
                    Primitive::Cylinder {
                        center: Vec3::ZERO,
                        radius: body_radius,
                        height: body_length,
                    },
                    "body",
                ),
                (
                    Primitive::Cylinder {
                        center: Vec3::new(0.0, cap_y, 0.0),
                        radius: cap_radius,
                        height: cap_thickness,
                    },
                    "cap-top",
                ),
                (
                    Primitive::Cylinder {
                        center: Vec3::new(0.0, -cap_y, 0.0),
                        radius: cap_radius,
                        height: cap_thickness,
                    },
                    "cap-bottom",
                ),
            ],
        );

        let barcode = cylinder_side_barcode(&shape, 0, rng::range_f32(0.0, TAU));
        Self {
            shape,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Тубус стандартных пропорций.
    pub fn standard(mass: f32) -> Self {
        Self::new(0.12, 0.9, 0.16, 0.06, mass)
    }

    /// Создаёт сущность с визуальным представлением из примитивов Bevy.
    /// Материал корпуса товара.
    fn material() -> StandardMaterial {
        StandardMaterial {
            base_color: Color::srgb(0.55, 0.42, 0.28), // плотный картон
            perceptual_roughness: 0.85,
            ..default()
        }
    }

    pub fn spawn(
        self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        transform: Transform,
    ) -> Entity {
        let root = commands
            .spawn((transform, Visibility::default()))
            .id();
        self.spawn_visual(root, commands, meshes, materials);
        commands.entity(root).insert(self);

        root
    }
}

impl Tovar for TubusTovar {
    fn faces(&self) -> &[Face] {
        self.shape.faces()
    }

    fn barcode(&self) -> &Barcode {
        &self.barcode
    }

    fn barcode_mut(&mut self) -> &mut Barcode {
        &mut self.barcode
    }

    fn mass(&self) -> f32 {
        self.shape.mass()
    }

    fn moment_of_inertia(&self, axis: Vec3) -> f32 {
        self.shape.moment_of_inertia(axis)
    }

    fn support(&self, dir: Vec3) -> Vec3 {
        self.shape.support(dir)
    }

    fn support_points(&self, dir: Vec3) -> Vec<Vec3> {
        self.shape.support_points(dir)
    }

    fn support_points_unfiltered(&self, dir: Vec3) -> Vec<Vec3> {
        self.shape.support_points_unfiltered(dir)
    }

    fn body(&self) -> &RigidBody {
        &self.body
    }

    fn body_mut(&mut self) -> &mut RigidBody {
        &mut self.body
    }

    fn name(&self) -> &'static str {
        "Тубус"
    }

    fn spawn_visual(
        &self,
        root: Entity,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) {
        spawn_composite_visual(
            &self.shape,
            &self.barcode,
            Self::material(),
            root,
            commands,
            meshes,
            materials,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder::MAX_BARCODE_ARC;

    fn sample() -> TubusTovar {
        TubusTovar::standard(0.8)
    }

    #[test]
    fn barcode_on_body_side_with_limited_arc() {
        rng::reseed(32);
        for _ in 0..100 {
            let tubus = sample();
            let barcode = tubus.barcode();
            let face = &tubus.faces()[barcode.face_index];
            assert_eq!(face.name, "body");
            // Точка на боковой поверхности корпуса (тело симметрично,
            // центр масс в нуле).
            let radial =
                Vec2::new(barcode.local_position.x, barcode.local_position.z).length();
            assert!((radial - 0.12).abs() < 1e-4, "{radial}");
            assert!(barcode.size.x <= 0.12 * MAX_BARCODE_ARC + 1e-5);
            // По высоте — целиком на корпусе, не на заглушках.
            assert!(barcode.local_position.y.abs() + barcode.size.y / 2.0 <= 0.45 + 1e-4);
            // Нормаль наклейки близка к нормали сегмента-грани.
            assert!(barcode.normal.dot(face.normal) > 0.95);
        }
    }

    #[test]
    fn support_rests_on_cap_rims() {
        let tubus = sample();
        // По оси — внешний торец заглушки: 0.45 + 0.06.
        assert!((tubus.support(Vec3::Y).y - 0.51).abs() < 1e-4);
        // Поперёк — обод заглушки (0.16), а не корпус (0.12):
        // лёжа на боку тубус опирается заглушками.
        assert!((tubus.support(Vec3::X).x - 0.16).abs() < 1e-5);
        let s = tubus.support(Vec3::new(1.0, 0.0, 1.0).normalize());
        assert!((Vec2::new(s.x, s.z).length() - 0.16).abs() < 1e-5);
    }

    #[test]
    fn transverse_inertia_dominates() {
        // Длина многократно больше радиуса: поперечный момент (кувырок)
        // во много раз больше осевого (вращение вокруг своей оси).
        let tubus = sample();
        assert!(tubus.moment_of_inertia(Vec3::X) > 3.0 * tubus.moment_of_inertia(Vec3::Y));
    }
}
