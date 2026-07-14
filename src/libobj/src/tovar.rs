//! Интерфейс «Товар»: грани, штрих-код, физические методы `manipulate` и `noise`,
//! плюс generic-плагин Bevy, интегрирующий физику для любого типа, реализующего трейт.

use std::marker::PhantomData;

use bevy::ecs::component::Mutable;
use bevy::prelude::*;

use crate::rng;

/// Грань объекта: четырёхугольник в локальных координатах объекта.
#[derive(Debug, Clone)]
pub struct Face {
    pub name: &'static str,
    /// Вершины против часовой стрелки, если смотреть снаружи.
    pub vertices: [Vec3; 4],
    /// Внешняя нормаль грани.
    pub normal: Vec3,
}

impl Face {
    pub fn center(&self) -> Vec3 {
        self.vertices.iter().copied().sum::<Vec3>() / 4.0
    }
}

/// Порог повреждения штрих-кода: при `damage >= BARCODE_FAIL_THRESHOLD`
/// считывание всегда возвращает неудачу.
pub const BARCODE_FAIL_THRESHOLD: f32 = 0.5;

/// Минимальный косинус угла между нормалью штрих-кода и мировой вертикалью,
/// при котором сканер «видит» код (соответствует отклонению примерно до 30°).
pub const SCAN_UP_MIN_COS: f32 = 0.866;

/// Шанс повредить штрих-код при одном вызове `manipulate`.
pub const MANIPULATE_DAMAGE_CHANCE: f32 = 0.05;

/// Диапазон повреждения за одну неудачную манипуляцию (доля от 1).
pub const MANIPULATE_DAMAGE_MIN: f32 = 0.05;
pub const MANIPULATE_DAMAGE_MAX: f32 = 0.30;

/// Положение штрих-кода на объекте.
#[derive(Debug, Clone)]
pub struct Barcode {
    /// Индекс грани (в `Tovar::faces()`), на которой наклеен штрих-код.
    pub face_index: usize,
    /// Центр штрих-кода в локальных координатах объекта.
    pub local_position: Vec3,
    /// Размер наклейки (ширина × высота).
    pub size: Vec2,
    /// Внешняя нормаль поверхности в точке наклейки (локальные координаты).
    pub normal: Vec3,
    /// Накопленное повреждение: 0 — целый, 1 — полностью уничтожен.
    pub damage: f32,
}

impl Barcode {
    /// Добавляет повреждение, суммарное значение ограничено `[0, 1]`.
    pub fn apply_damage(&mut self, amount: f32) {
        self.damage = (self.damage + amount).clamp(0.0, 1.0);
    }

    /// Вероятность успешного считывания (без учёта ориентации):
    /// линейно падает от 1 при `damage = 0` до 0 на пороге
    /// [`BARCODE_FAIL_THRESHOLD`]; выше порога — всегда 0.
    pub fn read_probability(&self) -> f32 {
        if self.damage >= BARCODE_FAIL_THRESHOLD {
            0.0
        } else {
            1.0 - self.damage / BARCODE_FAIL_THRESHOLD
        }
    }
}

/// Причина неудачного считывания штрих-кода.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanError {
    /// Штрих-код не находится наверху объекта — сканер его не видит.
    BarcodeNotUp,
    /// Код виден, но считать не удалось (повреждение).
    ReadFailed,
}

/// Условия вращения для `manipulate`.
#[derive(Debug, Clone)]
pub struct ManipulateConditions {
    /// Ось вращения в мировых координатах (нормализуется автоматически).
    pub axis: Vec3,
    /// Прикладываемый крутящий момент, Н·м.
    pub torque: f32,
    /// Длительность приложения момента, с.
    pub duration: f32,
    /// Ограничение угловой скорости, рад/с.
    pub max_angular_speed: f32,
}

/// Текущая манипуляция (момент прикладывается, пока `elapsed < duration`).
#[derive(Debug, Clone)]
pub struct ActiveManipulation {
    pub conditions: ManipulateConditions,
    pub elapsed: f32,
}

/// Физическое состояние твёрдого тела.
#[derive(Debug, Clone, Default)]
pub struct RigidBody {
    pub linear_velocity: Vec3,
    /// Вектор угловой скорости ω (направление — ось, длина — рад/с).
    pub angular_velocity: Vec3,
    pub active_manipulation: Option<ActiveManipulation>,
}

/// Интерфейс объекта «товар».
pub trait Tovar {
    /// Грани объекта.
    fn faces(&self) -> &[Face];

    /// Положение штрих-кода.
    fn barcode(&self) -> &Barcode;

    /// Изменяемый доступ к штрих-коду (повреждение при манипуляциях).
    fn barcode_mut(&mut self) -> &mut Barcode;

    /// Масса, кг.
    fn mass(&self) -> f32;

    /// Момент инерции вокруг оси через центр масс, кг·м².
    fn moment_of_inertia(&self, axis: Vec3) -> f32;

    fn body(&self) -> &RigidBody;
    fn body_mut(&mut self) -> &mut RigidBody;

    /// Вращает объект по заданным условиям в соответствии с физикой:
    /// момент `torque` в течение `duration` секунд даёт угловое ускорение
    /// α = τ / I; скорость ограничивается `max_angular_speed` и гасится
    /// демпфированием после снятия момента.
    ///
    /// С вероятностью [`MANIPULATE_DAMAGE_CHANCE`] (5 %) манипуляция
    /// повреждает штрих-код на случайную долю из диапазона
    /// [`MANIPULATE_DAMAGE_MIN`]..[`MANIPULATE_DAMAGE_MAX`].
    fn manipulate(&mut self, conditions: ManipulateConditions) {
        if rng::chance(MANIPULATE_DAMAGE_CHANCE) {
            self.barcode_mut()
                .apply_damage(rng::range_f32(MANIPULATE_DAMAGE_MIN, MANIPULATE_DAMAGE_MAX));
        }
        self.body_mut().active_manipulation = Some(ActiveManipulation {
            conditions,
            elapsed: 0.0,
        });
    }

    /// Пытается считать штрих-код у объекта с мировым положением `transform`.
    ///
    /// Сначала проверяется, что код находится наверху: мировая нормаль
    /// наклейки должна отклоняться от вертикали не сильнее, чем допускает
    /// [`SCAN_UP_MIN_COS`], иначе — [`ScanError::BarcodeNotUp`]. Затем
    /// разыгрывается само считывание: вероятность успеха
    /// ([`Barcode::read_probability`]) падает с ростом повреждения, а при
    /// повреждении не ниже [`BARCODE_FAIL_THRESHOLD`] равна нулю —
    /// [`ScanError::ReadFailed`].
    fn scan(&self, transform: &Transform) -> Result<(), ScanError> {
        let barcode = self.barcode();
        let world_normal = transform.rotation * barcode.normal;
        if world_normal.dot(Vec3::Y) < SCAN_UP_MIN_COS {
            return Err(ScanError::BarcodeNotUp);
        }
        if rng::chance(barcode.read_probability()) {
            Ok(())
        } else {
            Err(ScanError::ReadFailed)
        }
    }

    /// Толкает объект в сторону `direction` с заданной силой:
    /// мгновенный импульс J = `force` (Н·с) даёт Δv = J / m.
    fn noise(&mut self, direction: Vec3, force: f32) {
        let dir = direction.normalize_or_zero();
        let mass = self.mass();
        self.body_mut().linear_velocity += dir * (force / mass);
    }
}

/// Коэффициенты вязкого демпфирования (доля скорости, теряемая за секунду).
const LINEAR_DAMPING: f32 = 0.6;
const ANGULAR_DAMPING: f32 = 0.8;

/// Плагин, интегрирующий физику для любого компонента, реализующего [`Tovar`].
pub struct TovarPhysicsPlugin<T>(PhantomData<T>);

impl<T> Default for TovarPhysicsPlugin<T> {
    fn default() -> Self {
        Self(PhantomData)
    }
}

impl<T: Tovar + Component<Mutability = Mutable>> Plugin for TovarPhysicsPlugin<T> {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, integrate::<T>);
    }
}

/// Шаг интеграции: приложение момента манипуляции, демпфирование,
/// обновление поворота и позиции по угловой и линейной скорости.
fn integrate<T: Tovar + Component<Mutability = Mutable>>(
    time: Res<Time>,
    mut query: Query<(&mut Transform, &mut T)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (mut transform, mut tovar) in &mut query {
        // Приложение крутящего момента активной манипуляции.
        if let Some(mut manipulation) = tovar.body().active_manipulation.clone() {
            let axis = manipulation.conditions.axis.normalize_or_zero();
            let inertia = tovar.moment_of_inertia(axis).max(1e-6);
            let alpha = manipulation.conditions.torque / inertia;
            let max_speed = manipulation.conditions.max_angular_speed;

            let body = tovar.body_mut();
            body.angular_velocity += axis * alpha * dt;
            if body.angular_velocity.length() > max_speed {
                body.angular_velocity = body.angular_velocity.normalize() * max_speed;
            }

            manipulation.elapsed += dt;
            body.active_manipulation = if manipulation.elapsed >= manipulation.conditions.duration
            {
                None
            } else {
                Some(manipulation)
            };
        }

        // Вязкое демпфирование.
        {
            let body = tovar.body_mut();
            body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
            body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
        }

        // Интеграция: ω и v — в мировых координатах.
        let body = tovar.body();
        if body.angular_velocity.length_squared() > 1e-10 {
            transform.rotation =
                (Quat::from_scaled_axis(body.angular_velocity * dt) * transform.rotation)
                    .normalize();
        }
        transform.translation += body.linear_velocity * dt;
    }
}
