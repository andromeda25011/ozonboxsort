//! Интерфейс «Товар»: грани, штрих-код, физические методы `manipulate` и `noise`,
//! плюс generic-плагин Bevy, интегрирующий физику для любого типа, реализующего трейт.
//!
//! Плагин учитывает гравитацию и столкновение с полом (`y = 0`).
//! Точка контакта ищется опорной функцией [`Tovar::support`], а удар
//! разрешается полной импульсной формулой твёрдого тела — с плечом от
//! центра масс и вращательным членом:
//!
//! ```text
//! j = −(1 + e)·(v_p·n) / (1/m + n·(((r×n)/I)×r))
//! ```
//!
//! где `v_p` — скорость точки контакта, `r` — плечо, `e` — коэффициент
//! восстановления, `I` — момент инерции вокруг оси `r×n`.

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

/// Ускорение свободного падения, м/с².
pub const GRAVITY: f32 = 9.81;

/// Высота пола в мировых координатах.
pub const FLOOR_Y: f32 = 0.0;

/// Коэффициент восстановления при ударе о пол (доля отскока).
pub const RESTITUTION: f32 = 0.3;

/// Скорость сближения, ниже которой удар считается неупругим —
/// иначе покоящиеся объекты бесконечно мелко подпрыгивают.
const RESTING_SPEED: f32 = 0.5;

/// Допуск по проникновению вершины под пол, при котором грань опоры
/// (см. [`Tovar::resting_face`]) считается плоско лежащей: если все её
/// вершины не глубже этого порога под полом, объект уже покоится этой
/// гранью, и вместо импульса с плечом применяется выравнивание
/// (см. [`resolve_floor_collision`]).
const FLAT_REST_EPSILON: f32 = 0.02;

/// Число полос в отрисовке штрих-кода (см. [`Barcode::bar_widths`]).
pub const BARCODE_BARS: usize = 9;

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
    /// Условное числовое содержимое кода — то, что «считывает» сканер.
    /// Ширины полос в отрисовке получаются из его битов ([`Self::bar_widths`]),
    /// поэтому у разных товаров узор действительно разный, а не декоративный.
    pub code: u32,
}

impl Barcode {
    /// Добавляет повреждение, суммарное значение ограничено `[0, 1]`.
    pub fn apply_damage(&mut self, amount: f32) {
        self.damage = (self.damage + amount).clamp(0.0, 1.0);
    }

    /// Относительные ширины полос ([`BARCODE_BARS`] штук, доля `[0, 1]` от
    /// максимальной ширины), полученные из бит [`Self::code`]: единичный бит —
    /// широкая полоса, нулевой — узкая. Так узор действительно кодирует
    /// содержимое кода, а не является декоративным чередованием.
    pub fn bar_widths(&self) -> [f32; BARCODE_BARS] {
        std::array::from_fn(|i| {
            if (self.code >> (i as u32 % 32)) & 1 == 1 {
                0.9
            } else {
                0.5
            }
        })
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

/// Случайное положение прямоугольной наклейки на плоской грани-параллелограмме,
/// гарантированно целиком внутри грани. `fraction` — размер наклейки в долях
/// длин сторон грани, `min_edge` — минимальная абсолютная длина стороны
/// наклейки. `None` — наклейка на этой грани не помещается или слишком мала.
pub(crate) fn planar_barcode_placement(
    face: &Face,
    fraction: Vec2,
    min_edge: f32,
) -> Option<(Vec3, Vec2)> {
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

    let size = Vec2::new(la * fraction.x, lb * fraction.y);
    if size.x < min_edge || size.y < min_edge {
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

/// Выбирает случайный вариант размещения штрих-кода из кандидатов
/// `(индекс грани, (позиция, размер))`. При пустом списке (вырожденный
/// объект) — крошечная наклейка в центре первой грани.
pub(crate) fn barcode_from_candidates(
    candidates: Vec<(usize, (Vec3, Vec2))>,
    faces: &[Face],
) -> Barcode {
    if candidates.is_empty() {
        let face = &faces[0];
        return Barcode {
            face_index: 0,
            local_position: face.center(),
            size: Vec2::splat(0.01),
            normal: face.normal,
            damage: 0.0,
            code: random_barcode_value(),
        };
    }
    let (face_index, (local_position, size)) = candidates[rng::range_usize(candidates.len())];
    Barcode {
        face_index,
        local_position,
        size,
        normal: faces[face_index].normal,
        damage: 0.0,
        code: random_barcode_value(),
    }
}

/// Случайное значение содержимого штрих-кода.
pub(crate) fn random_barcode_value() -> u32 {
    rng::range_u32()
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

    /// Опорная функция для столкновений: самая дальняя точка объекта
    /// в направлении `dir` (локальные координаты).
    ///
    /// Реализация по умолчанию перебирает вершины граней; типы с
    /// криволинейными поверхностями (цилиндры, составные тела)
    /// переопределяют её аналитически, учитывая кривизну.
    fn support(&self, dir: Vec3) -> Vec3 {
        let mut best = Vec3::ZERO;
        let mut best_d = f32::MIN;
        for face in self.faces() {
            for v in face.vertices {
                let d = v.dot(dir);
                if d > best_d {
                    best_d = d;
                    best = v;
                }
            }
        }
        best
    }

    /// Грань, которой объект опирается на пол в направлении `dir`
    /// (локальные координаты «вниз»): та, чья нормаль наиболее
    /// противоположна `dir` (`-normal.dot(dir)` максимален). При падении
    /// на угол/ребро эта грань лишь приблизительна, но при истинном
    /// плоском покое (объект уже лежит) она даёт точную опорную плоскость —
    /// в отличие от [`Self::support`], которая называет только одну
    /// вершину и не различает «лежит плашмя» от «стоит на углу».
    ///
    /// Раньше манифолд контакта строился по эпсилону между глубинами
    /// вершин вдоль `dir` — но при малейшем наклоне (даже доли градуса от
    /// микро-вращения на предыдущем кадре) разница глубин у вершин плоской
    /// грани легко превышает такой эпсилон, манифолд схлопывается обратно
    /// к одной вершине, и дрожание возвращается. Выбор по нормали грани
    /// от наклона не зависит.
    fn resting_face(&self, dir: Vec3) -> &Face {
        self.faces()
            .iter()
            .max_by(|a, b| {
                (-a.normal.dot(dir))
                    .partial_cmp(&(-b.normal.dot(dir)))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("у товара должна быть хотя бы одна грань")
    }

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

/// Шаг интеграции: гравитация, приложение момента манипуляции,
/// демпфирование, обновление поворота и позиции по угловой и линейной
/// скорости, затем разрешение столкновения с полом.
fn integrate<T: Tovar + Component<Mutability = Mutable>>(
    time: Res<Time>,
    mut query: Query<(&mut Transform, &mut T)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (mut transform, mut tovar) in &mut query {
        // Гравитация.
        tovar.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;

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

        // Столкновение с полом.
        resolve_floor_collision(&mut *transform, &mut *tovar);
    }
}

/// Разрешение столкновения объекта с полом `y = FLOOR_Y`.
///
/// Точка контакта — опорная точка тела в направлении «вниз» (в локальных
/// координатах — `R⁻¹·(−Y)`). Если она ниже пола, дальнейшая обработка
/// зависит от того, покоится ли объект уже плоской гранью
/// ([`Tovar::resting_face`]) или касается пола одной точкой (угол, ребро,
/// ещё катится/падает):
///
/// - **Плоский покой** (все вершины опорной грани не глубже
///   [`FLAT_REST_EPSILON`] под полом): вместо импульса с плечом от одной
///   вершины — выравнивание. Раньше выталкивание сдвигало весь объект по Y
///   на основании одной точки, но не убирало наклон: остальные вершины
///   грани при этом уходили под пол ещё глубже, на следующем кадре опорной
///   становилась уже другая вершина, её выталкивало — и так по кругу
///   (видимое перекатывание с угла на угол). Здесь вместо этого нормаль
///   опорной грани довыравнивается точно до мировой `−Y` (грань смотрит
///   вниз, на пол), объект целиком поднимается по этой грани, а угловая
///   скорость и вертикальная составляющая линейной — гасятся: и то, и
///   другое — источник наклона, а не то, что нужно сохранить у объекта,
///   который уже лежит.
/// - **Точечный контакт** (объект стоит на углу/ребре или падает не
///   плашмя): обычная импульсная формула твёрдого тела с плечом от точки
///   опоры —
///
///   ```text
///   j = −(1 + e)·(v_p·n) / (1/m + n·(((r×n)/I)×r))
///   ```
///
///   Именно так объект переворачивается с угла на грань при падении.
pub(crate) fn resolve_floor_collision<T: Tovar>(transform: &mut Transform, tovar: &mut T) {
    let local_down = (transform.rotation.inverse() * Vec3::NEG_Y).normalize_or_zero();
    let contact_local = tovar.support(local_down);
    let contact = transform.transform_point(contact_local);
    if contact.y >= FLOOR_Y {
        return;
    }

    let resting_face = tovar.resting_face(local_down);
    let face_vertices = resting_face.vertices;
    let face_normal = resting_face.normal;

    let heights = |t: &Transform| {
        face_vertices
            .iter()
            .map(|&v| t.transform_point(v).y)
            .fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)))
    };
    let (lowest, highest) = heights(transform);
    // Плоский покой — не «неглубоко под полом», а «все вершины грани на
    // одной высоте», то есть грань параллельна полу независимо от того,
    // насколько глубоко она в него ушла за этот шаг интеграции.
    if highest - lowest <= FLAT_REST_EPSILON {
        // Выравниваем грань точно по полу вместо одноточечного
        // выталкивания, которое оставляло бы наклон. Нормаль опорной
        // грани — внешняя, то есть направлена от объекта к полу вниз,
        // поэтому выравниваем её к NEG_Y, а не к Y (иначе объект
        // переворачивается на 180°).
        let world_normal = (transform.rotation * face_normal).normalize_or_zero();
        transform.rotation = (Quat::from_rotation_arc(world_normal, Vec3::NEG_Y)
            * transform.rotation)
            .normalize();

        let (lowest_after, _) = heights(transform);
        transform.translation.y += FLOOR_Y - lowest_after;

        let body = tovar.body_mut();
        body.angular_velocity = Vec3::ZERO;
        body.linear_velocity.y = body.linear_velocity.y.max(0.0);
        return;
    }

    // Точечный контакт: выталкивание по одной опорной точке и импульс
    // твёрдого тела с плечом от неё — объект ещё не лежит плашмя.
    transform.translation.y += FLOOR_Y - contact.y;

    let r = transform.rotation * contact_local;
    let normal = Vec3::Y;
    let v_contact = {
        let body = tovar.body();
        body.linear_velocity + body.angular_velocity.cross(r)
    };
    let normal_speed = v_contact.dot(normal);
    if normal_speed >= 0.0 {
        return; // точки контакта уже расходятся
    }

    // Медленное сближение гасим полностью (объект «ложится» на пол).
    let e = if -normal_speed < RESTING_SPEED {
        0.0
    } else {
        RESTITUTION
    };

    let rxn = r.cross(normal);
    let (angular_term, inertia) = if rxn.length_squared() > 1e-10 {
        let inertia = tovar.moment_of_inertia(rxn.normalize());
        (((rxn / inertia).cross(r)).dot(normal), inertia)
    } else {
        (0.0, 1.0)
    };
    let j = -(1.0 + e) * normal_speed / (1.0 / tovar.mass() + angular_term);
    let impulse = normal * j;

    let mass = tovar.mass();
    let angular_delta = if rxn.length_squared() > 1e-10 {
        r.cross(impulse) / inertia
    } else {
        Vec3::ZERO
    };
    let body = tovar.body_mut();
    body.linear_velocity += impulse / mass;
    body.angular_velocity += angular_delta;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parallelogram::ParallelogramTovar;

    #[test]
    fn floor_collision_pushes_out_and_separates_contact() {
        crate::rng::reseed(31);
        let mut t = ParallelogramTovar::new(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.5, 2.0);
        // Низ коробки (y = −0.5 локально) ниже пола, движение вниз.
        let mut transform = Transform::from_xyz(0.0, 0.1, 0.0);
        t.body_mut().linear_velocity = Vec3::new(0.0, -3.0, 0.0);

        resolve_floor_collision(&mut transform, &mut t);

        // Опорная точка вытолкнута на уровень пола.
        let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
        let contact_local = t.support(local_down);
        assert!(transform.transform_point(contact_local).y >= FLOOR_Y - 1e-5);

        // Точка контакта после удара не сближается с полом.
        let body = t.body();
        let r = transform.rotation * contact_local;
        let v_contact = body.linear_velocity + body.angular_velocity.cross(r);
        assert!(v_contact.dot(Vec3::Y) >= -1e-4, "{v_contact:?}");
    }

    #[test]
    fn default_support_finds_farthest_vertex() {
        let t = ParallelogramTovar::new(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.5, 2.0);
        // Габариты коробки: 1 × 1 × 0.5, центр в нуле.
        assert!((t.support(Vec3::X).x - 0.5).abs() < 1e-5);
        assert!((t.support(Vec3::NEG_Y).y + 0.5).abs() < 1e-5);
        assert!((t.support(Vec3::Z).z - 0.25).abs() < 1e-5);
    }
}
