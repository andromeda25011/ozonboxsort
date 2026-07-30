//! Товар-стол: составной объект из пяти примитивов — параллелепипеда
//! и четырёх цилиндров.
//!
//! ```text
//!   ┌───────────────────────┐
//!   │      столешница       │   ← широкий плоский параллелепипед
//!   └───────────────────────┘
//!     ║                   ║
//!     ║       ножки       ║      ← четыре цилиндра по углам
//!     ║                   ║
//! ```
//!
//! Масса распределяется по объёмам (почти вся — в столешнице), момент
//! инерции считается с переносом по теореме Штейнера (ножки далеко от
//! центра масс), столкновения — через опорную функцию составного тела:
//! стол падает на пол именно ножками.
//!
//! Размещение штрих-кода у стола своё: наклейка клеится на случайную
//! грань **столешницы** — верх, низ или один из четырёх торцов — и
//! всегда целиком внутри выбранной грани. На ножки код не клеится:
//! они слишком тонкие, наклейку на них нельзя было бы считать.

use bevy::prelude::*;

use crate::composite::{spawn_composite_visual, CompositeBody, Primitive};
use crate::tovar::{
    barcode_from_candidates, planar_barcode_placement, Barcode, Face, RigidBody, Tovar,
};

/// Размер наклейки в долях сторон грани столешницы.
const BARCODE_FRACTION: Vec2 = Vec2::new(0.35, 0.35);

/// Товар-стол. Центр масс — в начале локальных координат.
#[derive(Component)]
pub struct TableTovar {
    shape: CompositeBody,
    barcode: Barcode,
    body: RigidBody,
}

impl TableTovar {
    /// `top_half` — полуразмеры столешницы, `leg_radius`/`leg_height` —
    /// ножки-цилиндры (ставятся по углам с отступом в два радиуса),
    /// `mass` — общая масса.
    pub fn new(top_half: Vec3, leg_radius: f32, leg_height: f32, mass: f32) -> Self {
        let inset = leg_radius * 2.0;
        let leg_x = top_half.x - inset;
        let leg_z = top_half.z - inset;

        // Столешница — примитив 0 (к ней привязан штрих-код), затем ножки.
        let mut parts: Vec<(Primitive, &'static str)> = vec![(
            Primitive::Cuboid {
                center: Vec3::new(0.0, leg_height + top_half.y, 0.0),
                half: top_half,
            },
            "top",
        )];
        for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            parts.push((
                Primitive::Cylinder {
                    center: Vec3::new(sx * leg_x, leg_height / 2.0, sz * leg_z),
                    radius: leg_radius,
                    height: leg_height,
                },
                "leg",
            ));
        }

        let shape = CompositeBody::new(mass, parts);
        let barcode = tabletop_barcode(&shape);
        Self {
            shape,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Стол стандартных пропорций.
    pub fn standard(mass: f32) -> Self {
        Self::new(Vec3::new(0.7, 0.05, 0.5), 0.06, 0.6, mass)
    }

    /// Создаёт сущность с визуальным представлением из примитивов Bevy.
    /// Материал корпуса товара.
    fn material() -> StandardMaterial {
        StandardMaterial {
            base_color: Color::srgb(0.5, 0.34, 0.2), // дерево
            perceptual_roughness: 0.8,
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

/// Штрих-код стола: случайная грань столешницы (примитив 0), наклейка
/// целиком внутри грани.
fn tabletop_barcode(shape: &CompositeBody) -> Barcode {
    let faces = shape.faces();
    let candidates: Vec<(usize, (Vec3, Vec2))> = shape
        .face_range(0)
        .filter_map(|i| {
            planar_barcode_placement(&faces[i], BARCODE_FRACTION, 0.01).map(|p| (i, p))
        })
        .collect();
    barcode_from_candidates(candidates, faces)
}

impl Tovar for TableTovar {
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
        "Стол"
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
    use crate::rng;

    #[test]
    fn barcode_on_tabletop_fully_inside() {
        rng::reseed(22);
        for _ in 0..100 {
            let table = TableTovar::standard(8.0);
            let barcode = table.barcode();
            let face = &table.faces()[barcode.face_index];
            assert_eq!(face.name, "top", "код только на столешнице");

            let origin = face.vertices[0];
            let ea = face.vertices[1] - origin;
            let eb = face.vertices[3] - origin;
            let n = ea.cross(eb);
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
    fn support_spans_height_and_top_width() {
        let table = TableTovar::standard(8.0);
        let height = table.support(Vec3::Y).y - table.support(Vec3::NEG_Y).y;
        // Ножки 0.6 + столешница 0.1.
        assert!((height - 0.7).abs() < 1e-4, "{height}");
        // По ширине опора — край столешницы (шире, чем ножки).
        assert!((table.support(Vec3::X).x - 0.7).abs() < 1e-5);
    }

    #[test]
    fn legs_add_steiner_inertia_around_vertical() {
        // Вокруг вертикальной оси ножки дают перенос m·d², поэтому момент
        // больше, чем у одной столешницы такой же общей массы.
        let table = TableTovar::standard(8.0);
        let top_only = CompositeBody::new(
            8.0,
            vec![(
                Primitive::Cuboid {
                    center: Vec3::ZERO,
                    half: Vec3::new(0.7, 0.05, 0.5),
                },
                "top",
            )],
        );
        assert!(table.moment_of_inertia(Vec3::Y) > top_only.moment_of_inertia(Vec3::Y));
    }
}
