//! Товар-кастрюля: составной объект из цилиндра-корпуса и двух
//! ручек-параллелепипедов.
//!
//! ```text
//!   ▄▄▄┌──────────┐▄▄▄
//!   ▀▀▀│          │▀▀▀   ← ручки: кубоиды по бокам (±X), в верхней части
//!      │  корпус  │      ← цилиндр вдоль Y
//!      └──────────┘
//! ```
//!
//! Едет по сортировке «как есть» (обёрнута плёнкой): устойчиво стоит на
//! дне, а лёжа на боку ручки не дают ей ровно катиться. Масса
//! распределяется по объёмам (почти вся — в корпусе), момент инерции —
//! с переносом по теореме Штейнера, столкновения — через опорную функцию
//! составного тела (см. [`CompositeBody`]).
//!
//! Размещение штрих-кода у кастрюли своё: наклейка клеится на **бок
//! корпуса** с ограничением дуги ([`crate::cylinder::MAX_BARCODE_ARC`] —
//! сильнее изогнутый код не считать), а угол выбирается вне запретных
//! дуг вокруг ручек ([`HANDLE_KEEPOUT`]) — код, налезающий на ручку,
//! тоже было бы не считать.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use crate::composite::{barcode_sticker_parts, cylinder_side_barcode, CompositeBody, Primitive};
use crate::rng;
use crate::tovar::{Barcode, Face, RigidBody, Tovar};

/// Запретная дуга по обе стороны от каждой ручки (ручки стоят на углах
/// 0 и π). Сама наклейка занимает до ±[`crate::cylinder::MAX_BARCODE_ARC`]/2
/// (30°) от своего центра, поэтому запас 45° гарантирует зазор между
/// краем наклейки и ручкой.
const HANDLE_KEEPOUT: f32 = TAU / 8.0;

/// Товар-кастрюля. Центр масс — в начале локальных координат.
#[derive(Component)]
pub struct PotTovar {
    shape: CompositeBody,
    barcode: Barcode,
    body: RigidBody,
}

impl PotTovar {
    /// `body_radius`/`body_height` — корпус-цилиндр, `handle_half` —
    /// полуразмеры каждой из двух ручек (крепятся по ±X в верхней части
    /// корпуса), `mass` — общая масса.
    pub fn new(body_radius: f32, body_height: f32, handle_half: Vec3, mass: f32) -> Self {
        let handle_x = body_radius + handle_half.x;
        let handle_y = body_height * 0.75;
        let shape = CompositeBody::new(
            mass,
            vec![
                (
                    Primitive::Cylinder {
                        center: Vec3::new(0.0, body_height / 2.0, 0.0),
                        radius: body_radius,
                        height: body_height,
                    },
                    "body",
                ),
                (
                    Primitive::Cuboid {
                        center: Vec3::new(handle_x, handle_y, 0.0),
                        half: handle_half,
                    },
                    "handle",
                ),
                (
                    Primitive::Cuboid {
                        center: Vec3::new(-handle_x, handle_y, 0.0),
                        half: handle_half,
                    },
                    "handle",
                ),
            ],
        );

        let barcode = body_side_barcode(&shape);
        Self {
            shape,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Кастрюля стандартных пропорций.
    pub fn standard(mass: f32) -> Self {
        Self::new(0.35, 0.4, Vec3::new(0.08, 0.03, 0.12), mass)
    }

    /// Создаёт сущность с визуальным представлением из примитивов Bevy.
    pub fn spawn(
        self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        transform: Transform,
    ) -> Entity {
        let material = materials.add(StandardMaterial {
            base_color: Color::srgb(0.62, 0.64, 0.68), // нержавейка
            perceptual_roughness: 0.35,
            metallic: 0.7,
            ..default()
        });

        let parts = self.shape.visual_parts(meshes, &material);
        // Наклейка на изогнутом боку: тангенс — по окружности (Y × нормаль),
        // а не по хорде грани-сегмента — иначе наклейка была бы скошена
        // на половину угла сегмента.
        let tangent = Vec3::Y.cross(self.barcode.normal).normalize();
        let sticker_parts = barcode_sticker_parts(meshes, materials, &self.barcode, tangent);

        let root = commands
            .spawn((self, transform, Visibility::default()))
            .id();
        commands.entity(root).with_children(|parent| {
            for part in parts {
                parent.spawn(part);
            }
            for part in sticker_parts {
                parent.spawn(part);
            }
        });
        root
    }
}

/// Штрих-код кастрюли: бок корпуса (примитив 0), угол — вне запретных
/// дуг вокруг ручек.
fn body_side_barcode(shape: &CompositeBody) -> Barcode {
    let angle = if rng::chance(0.5) {
        rng::range_f32(HANDLE_KEEPOUT, PI - HANDLE_KEEPOUT)
    } else {
        rng::range_f32(PI + HANDLE_KEEPOUT, TAU - HANDLE_KEEPOUT)
    };
    cylinder_side_barcode(shape, 0, angle)
}

impl Tovar for PotTovar {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder::MAX_BARCODE_ARC;

    #[test]
    fn barcode_on_body_side_away_from_handles() {
        rng::reseed(31);
        for _ in 0..100 {
            let pot = PotTovar::standard(2.5);
            let barcode = pot.barcode();
            let face = &pot.faces()[barcode.face_index];
            assert_eq!(face.name, "body");
            // Бок: нормаль горизонтальна, точка на поверхности корпуса
            // (центр масс лежит на оси корпуса — ручки симметричны).
            assert!(barcode.normal.y.abs() < 1e-6);
            let radial =
                Vec2::new(barcode.local_position.x, barcode.local_position.z).length();
            assert!((radial - 0.35).abs() < 1e-4, "{radial}");
            // Дуга наклейки ограничена.
            assert!(barcode.size.x <= 0.35 * MAX_BARCODE_ARC + 1e-5);
            // Угол вне запретной дуги вокруг ручек (±45° от углов 0 и π):
            // |cos угла| не больше cos 45°.
            assert!(
                barcode.normal.x.abs() <= (HANDLE_KEEPOUT).cos() + 1e-5,
                "наклейка налезает на ручку: {:?}",
                barcode.normal
            );
        }
    }

    #[test]
    fn support_spans_body_and_handles() {
        let pot = PotTovar::standard(2.5);
        // По X опора — внешний край ручки: радиус + 2 полуширины ручки.
        assert!((pot.support(Vec3::X).x - (0.35 + 0.16)).abs() < 1e-4);
        // По Z ручек нет — опора на боку корпуса.
        assert!((pot.support(Vec3::Z).z - 0.35).abs() < 1e-4);
        // По высоте — ровно корпус (ручки внутри его высоты).
        let height = pot.support(Vec3::Y).y - pot.support(Vec3::NEG_Y).y;
        assert!((height - 0.4).abs() < 1e-4, "{height}");
    }

    #[test]
    fn handles_add_steiner_inertia_around_vertical() {
        // Ручки далеко от оси Y — их перенос по Штейнеру делает момент
        // больше, чем у одного корпуса той же общей массы.
        let pot = PotTovar::standard(2.5);
        let body_only = CompositeBody::new(
            2.5,
            vec![(
                Primitive::Cylinder {
                    center: Vec3::ZERO,
                    radius: 0.35,
                    height: 0.4,
                },
                "body",
            )],
        );
        assert!(pot.moment_of_inertia(Vec3::Y) > body_only.moment_of_inertia(Vec3::Y));
    }
}
