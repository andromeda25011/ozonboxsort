//! Товар-упаковка банок: блок 2×3 одинаковых банок-цилиндров, стянутых
//! термоплёнкой.
//!
//! ```text
//!   ⌀ ⌀ ⌀      ← вид сверху: 2 ряда по 3 банки,
//!   ⌀ ⌀ ⌀        соседние банки касаются боками
//! ```
//!
//! Первый товар с шестью независимыми опорами: стоя упаковка опирается
//! на пол ободами нижних торцов всех шести банок сразу (см.
//! [`crate::composite::CompositeBody::support_points`]), а упав на бок —
//! на образующие крайнего ряда. Масса делится поровну (объёмы банок
//! равны), момент инерции — с переносом по теореме Штейнера: банки
//! далеко от общего центра, поэтому упаковка заметно «неохотнее»
//! вращается, чем одна банка той же массы.
//!
//! Размещение штрих-кода: наклейка клеится на плёнку поверх **верхнего
//! торца случайной банки** — плоский круг, код гарантированно читается,
//! пока упаковка стоит. Бока для кода не годятся: банки в блоке заслоняют
//! друг друга, а на крайних код легко оказывается «внутрь» блока.

use bevy::prelude::*;

use crate::composite::{spawn_composite_visual, cap_barcode_placement, CompositeBody, Primitive};
use crate::rng;
use crate::tovar::{Barcode, Face, RigidBody, Tovar};

/// Банок в ряду (по Z) и рядов (по X).
const COLS: usize = 3;
const ROWS: usize = 2;

/// Товар-упаковка банок. Центр масс — в начале локальных координат.
#[derive(Component)]
pub struct CanPackTovar {
    shape: CompositeBody,
    barcode: Barcode,
    body: RigidBody,
}

impl CanPackTovar {
    /// `can_radius`/`can_height` — одна банка (ось — Y), `mass` — общая
    /// масса блока [`ROWS`]×[`COLS`]; соседние банки касаются боками.
    pub fn new(can_radius: f32, can_height: f32, mass: f32) -> Self {
        let mut parts: Vec<(Primitive, &'static str)> = Vec::with_capacity(ROWS * COLS);
        for row in 0..ROWS {
            for col in 0..COLS {
                let x = (row as f32 - (ROWS as f32 - 1.0) / 2.0) * can_radius * 2.0;
                let z = (col as f32 - (COLS as f32 - 1.0) / 2.0) * can_radius * 2.0;
                parts.push((
                    Primitive::Cylinder {
                        center: Vec3::new(x, can_height / 2.0, z),
                        radius: can_radius,
                        height: can_height,
                    },
                    "can",
                ));
            }
        }

        let shape = CompositeBody::new(mass, parts);
        let barcode = can_top_barcode(&shape);
        Self {
            shape,
            barcode,
            body: RigidBody::default(),
        }
    }

    /// Упаковка стандартных пропорций.
    pub fn standard(mass: f32) -> Self {
        Self::new(0.12, 0.32, mass)
    }

    /// Создаёт сущность с визуальным представлением из примитивов Bevy.
    /// Материал корпуса товара.
    fn material() -> StandardMaterial {
        StandardMaterial {
            base_color: Color::srgb(0.72, 0.74, 0.76), // алюминий под плёнкой
            perceptual_roughness: 0.45,
            metallic: 0.6,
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

/// Штрих-код упаковки: верхний торец случайной банки. У цилиндра первая
/// грань — верхний торец (см. `Primitive::faces`).
fn can_top_barcode(shape: &CompositeBody) -> Barcode {
    let index = rng::range_usize(shape.primitives().len());
    let (
        Primitive::Cylinder {
            center,
            radius,
            height,
        },
        _,
    ) = &shape.primitives()[index]
    else {
        unreachable!("все примитивы упаковки — банки-цилиндры");
    };
    let cap_center = *center + Vec3::Y * (height / 2.0);
    let (local_position, size) = cap_barcode_placement(cap_center, *radius);
    Barcode {
        face_index: shape.face_range(index).start,
        local_position,
        size,
        normal: Vec3::Y,
        damage: 0.0,
        code: crate::tovar::random_barcode_value(),
    }
}

impl Tovar for CanPackTovar {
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
        "Упаковка банок"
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

    fn sample() -> CanPackTovar {
        CanPackTovar::standard(3.0)
    }

    #[test]
    fn barcode_on_top_cap_of_some_can() {
        rng::reseed(33);
        for _ in 0..100 {
            let pack = sample();
            let barcode = pack.barcode();
            let face = &pack.faces()[barcode.face_index];
            assert_eq!(face.name, "can");
            assert!((barcode.normal - Vec3::Y).length() < 1e-6);
            // На уровне верхних торцов (блок симметричен, центр масс в
            // нуле — торцы на половине высоты банки).
            assert!((barcode.local_position.y - 0.16).abs() < 1e-4);
            // Наклейка целиком внутри круга какой-то банки.
            let inside_some_can = pack.shape.primitives().iter().any(|(p, _)| {
                let c = p.center();
                let d = Vec2::new(
                    barcode.local_position.x - c.x,
                    barcode.local_position.z - c.z,
                )
                .length();
                d + barcode.size.length() / 2.0 <= 0.12 + 1e-4
            });
            assert!(inside_some_can, "{:?}", barcode.local_position);
        }
    }

    #[test]
    fn standing_pack_rests_on_all_six_cans() {
        let pack = sample();
        let manifold = pack.support_points(Vec3::NEG_Y);
        // 6 банок × 4 точки обода нижнего торца каждой.
        assert_eq!(manifold.len(), 24, "{manifold:?}");
        // Все точки на одной глубине — банки одинаковой высоты.
        let depths: Vec<f32> = manifold.iter().map(|v| v.y).collect();
        let spread = depths.iter().cloned().fold(f32::MIN, f32::max)
            - depths.iter().cloned().fold(f32::MAX, f32::min);
        assert!(spread < 1e-4, "{depths:?}");
    }

    /// Регрессия: накренённая упаковка должна встать ровно на все шесть
    /// банок и замереть.
    ///
    /// Опора — 24 точки ободов. Линейное выталкивание поднимало на пол
    /// только самую глубокую точку и оставляло упаковку наклонённой, а
    /// `support_points` отфильтровывает точки по глубине относительно
    /// ТЕКУЩЕГО наклона — в манифолд попадали банки одного края, и
    /// противоположный повисал в воздухе, получая паразитный момент от
    /// импульсов.
    ///
    /// Выравнивание по такому обрезанному манифолду проблему не решало, а
    /// усугубляло: плоскость подмножества — не плоскость опоры, доворот
    /// уводил тело к случайной наклонной плоскости, на следующем кадре
    /// подмножество менялось, и упаковка гонялась за собственным
    /// манифолдом (в демо это выглядело как отъезжающая лампа). Поэтому
    /// выравнивание идёт по полной геометрии опоры
    /// (`support_points_unfiltered`), которая от наклона не зависит.
    #[test]
    fn upright_pack_does_not_jitter() {
        use crate::tovar::{resolve_floor_collision, GRAVITY};
        rng::reseed(78);
        let mut pack = sample();
        // Наклон заметный, а не микроскопический: именно так упаковка и
        // ведёт себя в демо после поворота — накренившись, она опирается
        // на банки одного края, те забирают весь манифолд, а
        // противоположный край повисает и начинает прыгать.
        let mut transform = Transform::from_xyz(0.0, 0.2, 0.0)
            .with_rotation(Quat::from_rotation_x(0.05) * Quat::from_rotation_z(0.04));

        let dt = 1.0 / 60.0;
        for _ in 0..120 {
            pack.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            let body = pack.body();
            if body.angular_velocity.length_squared() > 1e-10 {
                transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                    * transform.rotation)
                    .normalize();
            }
            transform.translation += body.linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut pack, dt);
        }

        let mut max_tilt_speed = 0.0f32;
        for _ in 0..180 {
            pack.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            let body = pack.body();
            if body.angular_velocity.length_squared() > 1e-10 {
                transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                    * transform.rotation)
                    .normalize();
            }
            transform.translation += body.linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut pack, dt);

            let w = pack.body().angular_velocity;
            let tilt = w - w.dot(Vec3::Y) * Vec3::Y;
            max_tilt_speed = max_tilt_speed.max(tilt.length());
        }

        assert!(
            max_tilt_speed < 0.05,
            "упаковка дрожит: угловая скорость крена {max_tilt_speed} рад/с"
        );
        let axis = transform.rotation * Vec3::Y;
        assert!(axis.dot(Vec3::Y) > 0.99, "упаковка завалилась: {axis:?}");

        // Главное свойство: после оседания упаковка стоит РОВНО — все 24
        // точки ободов лежат на полу, а не часть на полу и часть в
        // воздухе. Именно разброс по высоте и заставлял её прыгать: самая
        // глубокая часть забирала весь манифолд себе, остальные висели.
        let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
        let heights: Vec<f32> = pack
            .support_points(local_down)
            .iter()
            .map(|&p| transform.transform_point(p).y)
            .collect();
        let spread = heights.iter().copied().fold(f32::MIN, f32::max)
            - heights.iter().copied().fold(f32::MAX, f32::min);
        assert!(
            spread < 1e-3,
            "упаковка стоит криво, опоры на разной высоте: разброс {spread}, {heights:?}"
        );
    }

    #[test]
    fn support_spans_grid_dimensions() {
        let pack = sample();
        // По X — 2 ряда: край крайней банки на 2·r от центра.
        assert!((pack.support(Vec3::X).x - 0.24).abs() < 1e-4);
        // По Z — 3 банки: 2·r (центр крайней) + r (её бок).
        assert!((pack.support(Vec3::Z).z - 0.36).abs() < 1e-4);
        // По высоте — банка.
        let height = pack.support(Vec3::Y).y - pack.support(Vec3::NEG_Y).y;
        assert!((height - 0.32).abs() < 1e-4, "{height}");
    }
}
