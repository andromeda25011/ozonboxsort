//! Товар-гантель: составной объект из трёх цилиндров.
//!
//! ```text
//!   ▐███████▌   ← верхний диск (широкий плоский цилиндр)
//!       │
//!       │       ← гриф: тонкий длинный цилиндр вдоль Y
//!       │
//!   ▐███████▌   ← нижний диск
//! ```
//!
//! Тело симметрично, центр масс — в середине грифа. Почти вся масса —
//! в дисках, далеко от центра, поэтому поперечный момент инерции
//! (с переносом по теореме Штейнера) во много раз больше осевого —
//! гантель «неохотно» кувыркается и легко крутится вокруг своей оси.
//! Столкновения — через опорную функцию: лёжа на боку гантель
//! опирается на пол ободами дисков (кривизна учитывается аналитически).
//!
//! Размещение штрих-кода у гантели своё: наклейка клеится на **внешний
//! торец случайного из двух дисков** — это единственные крупные плоские
//! поверхности; наклейка ложится целиком внутри круга торца. На гриф
//! код не клеится (слишком тонкий), на обод дисков — тоже (слишком
//! сильный изгиб, код не считать).

use bevy::prelude::*;

use crate::composite::{spawn_composite_visual, cap_barcode_placement, CompositeBody, Primitive};
use crate::rng;
use crate::tovar::{Barcode, Face, RigidBody, Tovar};

/// Товар-гантель. Центр масс — в начале локальных координат, ось — Y.
#[derive(Component)]
pub struct DumbbellTovar {
    shape: CompositeBody,
    barcode: Barcode,
    body: RigidBody,
}

impl DumbbellTovar {
    /// `bar_radius`/`bar_length` — гриф, `disc_radius`/`disc_thickness` —
    /// диски на его концах, `mass` — общая масса.
    pub fn new(
        bar_radius: f32,
        bar_length: f32,
        disc_radius: f32,
        disc_thickness: f32,
        mass: f32,
    ) -> Self {
        let disc_y = bar_length / 2.0 + disc_thickness / 2.0;
        let shape = CompositeBody::new(
            mass,
            vec![
                (
                    Primitive::Cylinder {
                        center: Vec3::ZERO,
                        radius: bar_radius,
                        height: bar_length,
                    },
                    "bar",
                ),
                (
                    Primitive::Cylinder {
                        center: Vec3::new(0.0, disc_y, 0.0),
                        radius: disc_radius,
                        height: disc_thickness,
                    },
                    "disc-top",
                ),
                (
                    Primitive::Cylinder {
                        center: Vec3::new(0.0, -disc_y, 0.0),
                        radius: disc_radius,
                        height: disc_thickness,
                    },
                    "disc-bottom",
                ),
            ],
        );

        let barcode = disc_cap_barcode(&shape, disc_radius, disc_y + disc_thickness / 2.0);
        Self {
            shape,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Гантель стандартных пропорций.
    pub fn standard(mass: f32) -> Self {
        Self::new(0.05, 0.7, 0.28, 0.12, mass)
    }

    /// Создаёт сущность с визуальным представлением из примитивов Bevy.
    /// Материал корпуса товара.
    fn material() -> StandardMaterial {
        StandardMaterial {
            base_color: Color::srgb(0.2, 0.2, 0.24), // чугун
            perceptual_roughness: 0.35,
            metallic: 0.8,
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

/// Штрих-код гантели: внешний торец случайного из двух дисков.
/// `outer_y` — координата внешнего торца верхнего диска по оси Y.
fn disc_cap_barcode(shape: &CompositeBody, disc_radius: f32, outer_y: f32) -> Barcode {
    // Примитивы: 0 — гриф, 1 — верхний диск, 2 — нижний. У цилиндра
    // первые две грани — торцы: верхний, затем нижний.
    let top = rng::range_usize(2) == 0;
    let (face_index, cap_center, normal) = if top {
        (shape.face_range(1).start, Vec3::new(0.0, outer_y, 0.0), Vec3::Y)
    } else {
        (
            shape.face_range(2).start + 1,
            Vec3::new(0.0, -outer_y, 0.0),
            Vec3::NEG_Y,
        )
    };
    let (local_position, size) = cap_barcode_placement(cap_center, disc_radius);
    Barcode {
        face_index,
        local_position,
        size,
        normal,
        damage: 0.0,
        code: crate::tovar::random_barcode_value(),
    }
}

impl Tovar for DumbbellTovar {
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
        "Гантель"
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

    fn sample() -> DumbbellTovar {
        DumbbellTovar::standard(5.0)
    }

    #[test]
    fn barcode_on_outer_disc_cap_inside_circle() {
        rng::reseed(23);
        for _ in 0..100 {
            let dumbbell = sample();
            let barcode = dumbbell.barcode();
            let face = &dumbbell.faces()[barcode.face_index];
            assert!(face.name.starts_with("disc-"), "{}", face.name);
            // Торец: нормаль вертикальна и совпадает со знаком позиции.
            assert!(barcode.normal.y.abs() > 0.9);
            assert!(barcode.normal.y * barcode.local_position.y > 0.0);
            // Внешний торец: |y| = полудлина грифа + толщина диска.
            assert!((barcode.local_position.y.abs() - 0.47).abs() < 1e-4);
            // Наклейка целиком внутри круга торца.
            let radial =
                Vec2::new(barcode.local_position.x, barcode.local_position.z).length();
            assert!(radial + barcode.size.length() / 2.0 <= 0.28 + 1e-4);
        }
    }

    #[test]
    fn transverse_inertia_dominates() {
        // Диски далеко от центра масс: поперечный момент (Штейнер)
        // многократно превышает осевой.
        let dumbbell = sample();
        assert!(dumbbell.moment_of_inertia(Vec3::X) > 3.0 * dumbbell.moment_of_inertia(Vec3::Y));
    }

    #[test]
    fn support_matches_dimensions() {
        let dumbbell = sample();
        // По оси — внешний торец диска, по радиусу — обод диска.
        assert!((dumbbell.support(Vec3::Y).y - 0.47).abs() < 1e-5);
        assert!((dumbbell.support(Vec3::X).x - 0.28).abs() < 1e-5);
        // Лёжа на боку опора по диагонали остаётся на ободе диска.
        let s = dumbbell.support(Vec3::new(1.0, 0.0, 1.0).normalize());
        assert!((Vec2::new(s.x, s.z).length() - 0.28).abs() < 1e-5);
    }
}
