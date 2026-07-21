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
    /// `true` — грань лишь один сегмент многогранной аппроксимации
    /// изогнутой поверхности (боковина цилиндра), а не настоящая плоская
    /// грань объекта. Такие грани не должны считаться опорной плоскостью
    /// в [`Tovar::resting_face`]: цилиндр, лежащий на боку, физически
    /// касается пола линией по образующей (см. аналитический
    /// [`Tovar::support`] у [`crate::cylinder::CylinderTovar`]), а не
    /// одним из дискретных сегментов, которые лишь приближают его форму
    /// для отрисовки. Настоящие плоские грани (кубоид, торцы цилиндра) —
    /// `false`.
    pub curved_approximation: bool,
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

/// Минимальный косинус угла между нормалью грани опоры и направлением
/// «вниз», при котором грань вообще может считаться плоско лежащей на
/// полу (см. [`resolve_floor_collision`]). Без этой проверки
/// [`Tovar::resting_face`] у почти вертикальной боковой грани, которую
/// малый наклон тела сделал случайно почти горизонтальной по высоте
/// вершин, распознавалась бы как опорная — выравнивание доворачивало бы
/// тело на ~90° к этой грани, тело садилось на противоположную боковую
/// грань, та на следующем кадре сама проходила бы эту же (ошибочную)
/// проверку — и так до бесконечности, что выглядит как быстрое вращение.
const FLAT_REST_MIN_COS: f32 = 0.966; // ~15°

/// Допуск по `normal.dot(dir)` для [`Tovar::resting_face`]: грани, чья
/// нормаль отличается от самой выровненной вниз не более чем на этот
/// допуск, считаются равноправными кандидатами на опорную грань — среди
/// них дальше выбирается самая глубокая. Нужен, потому что нормали граней
/// точных примитивов (кубоид, цилиндр) совпадают или различаются на
/// пренебрежимо малую погрешность чисел с плавающей точкой, а не почти
/// совпадают — строгое равенство было бы хрупким.
const RESTING_FACE_NORMAL_EPSILON: f32 = 1e-4;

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

/// Угол поворота «на одну грань» для [`ManipulateConditions::for_face_turn`]:
/// прямой угол (90°) — достаточно, чтобы гарантированно перевалить через
/// ребро на соседнюю грань (следующую потенциальную область штрих-кода),
/// не привязываясь к точной геометрии конкретного товара (у коробки грани
/// действительно под 90°, у составных фигур вроде лампы/стола/гантели угол
/// между соседними гранями другой, но 90° в любом случае хватает, чтобы
/// перейти на новую грань, а не более того).
pub const FACE_TURN_ANGLE: f32 = std::f32::consts::FRAC_PI_2;

/// Условия вращения для `manipulate`.
///
/// Манипулятор — внешнее устройство, а не сила, действующая через центр
/// масс товара, поэтому угловая скорость задаётся напрямую, а не через
/// момент/инерцию: одна и та же манипуляция должна разворачивать любой
/// товар одинаково, независимо от его массы и формы. (Раньше здесь был
/// крутящий момент `torque`, поделённый на [`Tovar::moment_of_inertia`] —
/// но у лёгких тонких товаров вроде конверта момент инерции на порядки
/// меньше, чем у полноценной коробки при том же моменте, и тот же
/// manipulate раскручивал их до предельной скорости почти мгновенно,
/// визуально — рывком, тогда как коробка набирала ту же скорость заметно
/// медленнее.)
#[derive(Debug, Clone)]
pub struct ManipulateConditions {
    /// Ось вращения в мировых координатах (нормализуется автоматически).
    pub axis: Vec3,
    /// Угловая скорость, поддерживаемая на время манипуляции, рад/с.
    pub angular_speed: f32,
    /// Длительность манипуляции, с.
    pub duration: f32,
}

impl ManipulateConditions {
    /// Условия для поворота примерно на одну грань ([`FACE_TURN_ANGLE`])
    /// вокруг мировой оси `axis` с угловой скоростью `angular_speed`:
    /// длительность вычисляется как `FACE_TURN_ANGLE / angular_speed`,
    /// так что пользователю библиотеки не нужно считать её самостоятельно —
    /// достаточно задать желаемую скорость вращения.
    ///
    /// `angular_speed` должна быть положительной; неположительное значение
    /// даёт длительность `0.0` (манипуляция не окажет эффекта — вместо
    /// деления на ноль/отрицательное число).
    pub fn for_face_turn(axis: Vec3, angular_speed: f32) -> Self {
        let duration = if angular_speed > 0.0 {
            FACE_TURN_ANGLE / angular_speed
        } else {
            0.0
        };
        Self {
            axis,
            angular_speed,
            duration,
        }
    }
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
    /// (локальные координаты «вниз»): среди граней, чья нормаль наиболее
    /// совпадает с `dir` (`normal.dot(dir)` максимален, с допуском
    /// [`RESTING_FACE_NORMAL_EPSILON`] на числовую погрешность) — та, что
    /// глубже всех в направлении `dir` (`center().dot(dir)` максимален).
    /// При падении на угол/ребро эта грань лишь приблизительна, но при
    /// истинном плоском покое (объект уже лежит) она даёт точную опорную
    /// плоскость — в отличие от [`Self::support`], которая называет только
    /// одну вершину и не различает «лежит плашмя» от «стоит на углу».
    ///
    /// (Раньше здесь ошибочно максимизировался `-normal.dot(dir)`, то есть
    /// выбиралась грань, чья нормаль смотрит вверх, противоположную
    /// настоящей опорной — например, для коробки, честно лежащей на грани
    /// «front» normal(+Z), выбиралась противоположная «back». Дальше в
    /// [`resolve_floor_collision`] выравнивание доворачивало объект по
    /// этой неверной грани, переворачивая его почти на 180° за кадр; на
    /// следующем кадре по той же ошибочной логике выбиралась уже другая
    /// грань — устойчивый цикл, который выглядит как быстрое вращение.)
    ///
    /// Одной нормали недостаточно для составных тел: у лампы (основание +
    /// стойка + плафон, поставленные друг на друга по Y) низ основания,
    /// низ стойки-цилиндра и низ плафона — три РАЗНЫЕ грани с одной и той
    /// же нормалью `NEG_Y`, на разной высоте. Взятие первой попавшейся
    /// (или произвольной при равенстве — раньше здесь был просто
    /// `max_by` по одной нормали) могло выбрать, например, низ плафона —
    /// физически верхнюю, не касающуюся пола грань. Опорное выравнивание в
    /// [`resolve_floor_collision`] после этого поднимало тело так, чтобы
    /// эта высокая грань легла на пол, а настоящее основание проваливалось
    /// далеко под пол. Учёт глубины грани (`center().dot(dir)`) среди
    /// совпадающих по нормали кандидатов отличает такие грани друг от
    /// друга и выбирает действительно нижнюю.
    ///
    /// Раньше манифолд контакта строился по эпсилону между глубинами
    /// вершин вдоль `dir` — но при малейшем наклоне (даже доли градуса от
    /// микро-вращения на предыдущем кадре) разница глубин у вершин плоской
    /// грани легко превышает такой эпсилон, манифолд схлопывается обратно
    /// к одной вершине, и дрожание возвращается. Выбор по нормали грани
    /// от наклона не зависит.
    ///
    /// Грани с [`Face::curved_approximation`] исключаются из рассмотрения:
    /// это лишь сегменты многогранной аппроксимации изогнутой боковой
    /// поверхности (цилиндр), не настоящие плоские грани объекта. Цилиндр
    /// (сам по себе или как часть составного тела вроде стойки лампы),
    /// упавший на бок, при определённом угле поворота выставляет один из
    /// таких сегментов почти перпендикулярно `dir` — без этого исключения
    /// он ошибочно распознавался бы как опорная плоскость, и объект
    /// «прилипал» бы к текущему сегменту: выравнивание в
    /// [`resolve_floor_collision`] каждый кадр подгоняло бы поворот назад
    /// к этому сегменту, отменяя любое вращение (в том числе от
    /// манипулятора) и не давая телу докатиться до соседнего сегмента —
    /// видимая невозможность перевернуться, а из-за грубости
    /// многогранника — ещё и проваливание под пол на неверную глубину.
    fn resting_face(&self, dir: Vec3) -> &Face {
        let flat_faces = self.faces().iter().filter(|f| !f.curved_approximation);
        let best_normal_alignment = flat_faces
            .clone()
            .map(|f| f.normal.dot(dir))
            .fold(f32::MIN, f32::max);
        flat_faces
            .filter(|f| best_normal_alignment - f.normal.dot(dir) <= RESTING_FACE_NORMAL_EPSILON)
            .max_by(|a, b| {
                a.center()
                    .dot(dir)
                    .partial_cmp(&b.center().dot(dir))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect(
                "у товара должна быть хотя бы одна плоская (не аппроксимирующая кривизну) грань",
            )
    }

    fn body(&self) -> &RigidBody;
    fn body_mut(&mut self) -> &mut RigidBody;

    /// Вращает объект манипулятором: угловая скорость `angular_speed`
    /// вокруг мировой оси `axis` удерживается постоянной в течение
    /// `duration` секунд одинаково для любого товара (манипулятор
    /// прикладывается извне, а не через инерцию тела), затем гасится
    /// обычным демпфированием.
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

        // Вязкое демпфирование. Применяется до манипуляции: пока она
        // активна, apply_manipulation_torque ниже всё равно каждый кадр
        // жёстко переустанавливает угловую скорость — если демпфировать
        // после, оно бы гасило именно заданную манипулятором скорость,
        // и вращение чуть отставало бы от duration.
        {
            let body = tovar.body_mut();
            body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
            body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
        }

        apply_manipulation_torque(&mut *tovar, dt);

        // Интеграция: ω и v — в мировых координатах.
        let body = tovar.body();
        if body.angular_velocity.length_squared() > 1e-10 {
            transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                * transform.rotation)
                .normalize();
        }
        transform.translation += body.linear_velocity * dt;

        // Столкновение с полом.
        resolve_floor_collision(&mut *transform, &mut *tovar);
    }
}

/// Применяет активную манипуляцию (если она есть): угловая скорость
/// удерживается равной `conditions.angular_speed` вокруг мировой оси
/// `conditions.axis`, пока манипуляция не истекла.
///
/// Скорость задаётся напрямую, а не через момент и инерцию тела: манипулятор
/// разворачивает товар как внешнее устройство, поэтому один и тот же вызов
/// `manipulate` должен вращать любой товар одинаково быстро, независимо от
/// его массы и формы. (Раньше угловая скорость набиралась через
/// α = τ / [`Tovar::moment_of_inertia`] — и у лёгкого тонкого товара вроде
/// конверта момент инерции на порядки меньше, чем у полноценной коробки, так
/// что тот же момент раскручивал его до предельной скорости почти
/// мгновенно, рывком, тогда как коробка — заметно медленнее.)
pub(crate) fn apply_manipulation_torque<T: Tovar>(tovar: &mut T, dt: f32) {
    let Some(mut manipulation) = tovar.body().active_manipulation.clone() else {
        return;
    };

    let axis = manipulation.conditions.axis.normalize_or_zero();
    let body = tovar.body_mut();
    body.angular_velocity = axis * manipulation.conditions.angular_speed;

    manipulation.elapsed += dt;
    body.active_manipulation = if manipulation.elapsed >= manipulation.conditions.duration {
        None
    } else {
        Some(manipulation)
    };
}

/// Разрешение столкновения объекта с полом `y = FLOOR_Y`.
///
/// Точка контакта — опорная точка тела в направлении «вниз» (в локальных
/// координатах — `R⁻¹·(−Y)`). Если она ниже пола, дальнейшая обработка
/// зависит от того, покоится ли объект уже плоской гранью
/// ([`Tovar::resting_face`]) или касается пола одной точкой (угол, ребро,
/// ещё катится/падает):
///
/// - **Плоский покой** (нормаль опорной грани направлена по существу вниз —
///   косинус угла с `dir` не меньше [`FLAT_REST_MIN_COS`] — и все вершины
///   этой грани не глубже [`FLAT_REST_EPSILON`] под полом): вместо импульса
///   с плечом от одной вершины — выравнивание. Раньше выталкивание сдвигало
///   весь объект по Y на основании одной точки, но не убирало наклон:
///   остальные вершины грани при этом уходили под пол ещё глубже, на
///   следующем кадре опорной становилась уже другая вершина, её
///   выталкивало — и так по кругу (видимое перекатывание с угла на угол).
///   Здесь вместо этого нормаль опорной грани довыравнивается точно до
///   мировой `−Y` (грань смотрит вниз, на пол), объект целиком поднимается
///   по этой грани, а угловая скорость и вертикальная составляющая
///   линейной — гасятся: и то, и другое — источник наклона, а не то, что
///   нужно сохранить у объекта, который уже лежит. Проверка косинуса не
///   даёт принять за опорную боковую грань, которая лишь случайно (из-за
///   малого наклона тела) прошла бы проверку по высоте вершин — иначе
///   выравнивание разворачивало бы тело на ~90° к ней каждый кадр, и оно
///   металось бы между двумя боковыми гранями (см. [`FLAT_REST_MIN_COS`]).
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
    // насколько глубоко она в него ушла за этот шаг интеграции. Но этого
    // недостаточно: у почти вертикальной боковой грани при малом наклоне
    // тела высоты вершин тоже почти совпадают (грань видна «с ребра»), хотя
    // сама грань пол не касается. Поэтому дополнительно требуем, чтобы
    // нормаль грани была направлена по существу вниз.
    let is_flat_face = face_normal.dot(local_down) >= FLAT_REST_MIN_COS;
    if is_flat_face && highest - lowest <= FLAT_REST_EPSILON {
        // Выравниваем грань точно по полу вместо одноточечного
        // выталкивания, которое оставляло бы наклон. Нормаль опорной
        // грани — внешняя, то есть направлена от объекта к полу вниз,
        // поэтому выравниваем её к NEG_Y, а не к Y (иначе объект
        // переворачивается на 180°).
        let world_normal = (transform.rotation * face_normal).normalize_or_zero();
        transform.rotation =
            (Quat::from_rotation_arc(world_normal, Vec3::NEG_Y) * transform.rotation).normalize();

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

    /// Регрессия: коробка, почти стоящая на боковом ребре (наклонена на
    /// малый угол от вертикали), не должна каждый кадр телепортироваться
    /// между гранями. Раньше `resting_face` максимизировала
    /// `-normal.dot(dir)` — то есть находила грань, чья нормаль смотрит
    /// вверх (противоположно полу), а не вниз (в пол); для честно лежащей
    /// плашмя коробки это выбирало грань напротив настоящей опорной.
    /// В сочетании с этой ошибкой выравнивание в [`resolve_floor_collision`]
    /// доворачивало объект по неверной грани — почти на 180° за один
    /// кадр — и на следующем кадре то же самое повторялось с другой
    /// гранью: устойчивый цикл, который выглядит как быстрое вращение.
    #[test]
    fn near_vertical_face_does_not_trigger_flat_rest_flip() {
        crate::rng::reseed(7);
        let mut t = ParallelogramTovar::new(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.5, 2.0);
        let mut transform = Transform::from_xyz(0.0, 0.0, 0.0)
            .with_rotation(Quat::from_rotation_x(0.01) * Quat::from_rotation_z(0.005));

        let dt = 1.0 / 60.0;
        let mut max_rotation_step = 0.0f32;
        let mut prev_rotation = transform.rotation;
        for _ in 0..120 {
            t.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = t.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
            }
            let body = t.body();
            if body.angular_velocity.length_squared() > 1e-10 {
                transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                    * transform.rotation)
                    .normalize();
            }
            transform.translation += body.linear_velocity * dt;

            resolve_floor_collision(&mut transform, &mut t);

            let step_angle = prev_rotation.angle_between(transform.rotation);
            max_rotation_step = max_rotation_step.max(step_angle);
            prev_rotation = transform.rotation;
        }

        assert!(
            max_rotation_step < 0.5,
            "поворот телепортируется на большой угол за один кадр: {max_rotation_step} рад"
        );
    }

    #[test]
    fn resting_face_points_toward_floor_not_away() {
        // Коробка честно лежит плашмя на грани "front" (нормаль +Z в
        // локальных координатах, повёрнута так, что смотрит вниз).
        let t = ParallelogramTovar::new(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.5, 2.0);
        let rotation = Quat::from_rotation_arc(Vec3::Z, Vec3::NEG_Y);
        let local_down = (rotation.inverse() * Vec3::NEG_Y).normalize_or_zero();
        let face = t.resting_face(local_down);
        assert_eq!(face.name, "front", "выбрана не та грань: {}", face.name);
    }

    #[test]
    fn box_flat_on_floor_stays_still() {
        crate::rng::reseed(11);
        let mut t = ParallelogramTovar::new(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.5, 2.0);
        // Коробка уже лежит ровно на грани "front", вплотную к полу.
        let mut transform = Transform::from_xyz(0.0, 0.25, 0.0)
            .with_rotation(Quat::from_rotation_arc(Vec3::Z, Vec3::NEG_Y));

        let dt = 1.0 / 60.0;
        for _ in 0..60 {
            t.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = t.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
            }
            let body = t.body();
            if body.angular_velocity.length_squared() > 1e-10 {
                transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                    * transform.rotation)
                    .normalize();
            }
            transform.translation += body.linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut t);
        }

        assert!(
            (transform.translation.y - 0.25).abs() < 1e-3,
            "коробка не осталась на полу: y={}",
            transform.translation.y
        );
        assert!(
            t.body().angular_velocity.length() < 1e-3,
            "коробка не должна вращаться в состоянии покоя: {:?}",
            t.body().angular_velocity
        );
    }

    /// Регрессия: в demo.rs один и тот же вызов `manipulate` (клавиши R/T)
    /// применяется и к полноценной коробке, и к конверту — тому же
    /// параллелограмму, но с массой в 20 раз меньше и толщиной, стремящейся
    /// к нулю. Раньше угловая скорость набиралась через α = τ / I, а момент
    /// инерции конверта по любой оси на порядки меньше, чем у коробки —
    /// то же самое манипулирование раскручивало конверт до предельной
    /// скорости почти мгновенно (рывком), а коробку — заметно медленнее.
    /// Манипулятор — внешнее устройство, поэтому угловая скорость должна
    /// устанавливаться напрямую и быть одинаковой для обоих независимо от
    /// массы и формы.
    #[test]
    fn manipulate_gives_same_angular_speed_regardless_of_mass() {
        let mut korobka =
            ParallelogramTovar::new(Vec2::new(1.4, 0.0), Vec2::new(0.5, 0.9), 0.6, 2.0);
        let mut konvert =
            ParallelogramTovar::new(Vec2::new(1.4, 0.0), Vec2::new(0.5, 0.9), 1e-3, 0.1);
        assert!(konvert.mass() < korobka.mass() / 10.0);

        let conditions = || ManipulateConditions {
            axis: Vec3::X,
            angular_speed: 4.0,
            duration: 1.0,
        };
        korobka.manipulate(conditions());
        konvert.manipulate(conditions());

        let dt = 1.0 / 60.0;
        apply_manipulation_torque(&mut korobka, dt);
        apply_manipulation_torque(&mut konvert, dt);

        let korobka_speed = korobka.body().angular_velocity;
        let konvert_speed = konvert.body().angular_velocity;
        assert!(
            (korobka_speed - konvert_speed).length() < 1e-5,
            "коробка {korobka_speed:?} и конверт {konvert_speed:?} должны вращаться одинаково"
        );
        assert!(
            (korobka_speed.length() - 4.0).abs() < 1e-5,
            "{korobka_speed:?}"
        );
    }

    #[test]
    fn manipulation_ends_after_duration() {
        let mut t = ParallelogramTovar::new(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.5, 2.0);
        t.manipulate(ManipulateConditions {
            axis: Vec3::Y,
            angular_speed: 4.0,
            duration: 0.1,
        });

        apply_manipulation_torque(&mut t, 0.05);
        assert!(t.body().active_manipulation.is_some());
        assert!((t.body().angular_velocity.length() - 4.0).abs() < 1e-5);

        apply_manipulation_torque(&mut t, 0.06);
        assert!(t.body().active_manipulation.is_none());
    }

    #[test]
    fn for_face_turn_computes_duration_from_speed() {
        let conditions = ManipulateConditions::for_face_turn(Vec3::Y, 4.0);
        assert_eq!(conditions.axis, Vec3::Y);
        assert_eq!(conditions.angular_speed, 4.0);
        assert!((conditions.duration - FACE_TURN_ANGLE / 4.0).abs() < 1e-6);

        // Вдвое большая скорость — вдвое меньшая длительность: угол
        // поворота (площадь под графиком угловой скорости) неизменен.
        let faster = ManipulateConditions::for_face_turn(Vec3::Y, 8.0);
        assert!((faster.duration - conditions.duration / 2.0).abs() < 1e-6);
    }

    #[test]
    fn for_face_turn_actually_rotates_by_face_turn_angle() {
        let mut t = ParallelogramTovar::new(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.5, 2.0);
        let angular_speed = 3.0;
        t.manipulate(ManipulateConditions::for_face_turn(Vec3::Y, angular_speed));

        // Проигрываем манипуляцию небольшими шагами до её завершения и
        // считаем реально накопленный угол поворота, как это делает
        // interate: rotation += angular_velocity * dt.
        let mut rotation = Quat::IDENTITY;
        let dt = 1.0 / 240.0;
        loop {
            apply_manipulation_torque(&mut t, dt);
            let body = t.body();
            rotation = (Quat::from_scaled_axis(body.angular_velocity * dt) * rotation).normalize();
            if body.active_manipulation.is_none() {
                break;
            }
        }

        let turned_angle = rotation.to_axis_angle().1;
        assert!(
            (turned_angle - FACE_TURN_ANGLE).abs() < 0.05,
            "накопленный угол {turned_angle}, ожидался {FACE_TURN_ANGLE}"
        );
    }

    #[test]
    fn for_face_turn_nonpositive_speed_gives_zero_duration() {
        let conditions = ManipulateConditions::for_face_turn(Vec3::Y, 0.0);
        assert_eq!(conditions.duration, 0.0);
        let conditions = ManipulateConditions::for_face_turn(Vec3::Y, -1.0);
        assert_eq!(conditions.duration, 0.0);
    }

    /// Регрессия: составное тело лампы (основание + стойка-цилиндр +
    /// плафон, поставленные друг на друга по Y) при падении прямо вниз,
    /// без наклона, даёт нормали `NEG_Y` сразу у трёх граней на разных
    /// высотах — низ основания, низ стойки, низ плафона. Раньше
    /// `resting_face` выбирала между ними только по нормали и на равенстве
    /// брала произвольную (фактически — последнюю добавленную, то есть
    /// плафон), а не самую нижнюю. Выравнивание в `resolve_floor_collision`
    /// после этого поднимало тело так, чтобы низ плафона лёг на пол, а
    /// настоящее основание проваливалось глубоко под пол.
    #[test]
    fn lamp_settles_on_base_not_shade() {
        use crate::lamp::LampTovar;
        let mut lamp = LampTovar::standard(3.0);
        let mut transform = Transform::from_xyz(0.0, 0.05, 0.0);
        lamp.body_mut().linear_velocity = Vec3::new(0.0, -3.0, 0.0);

        let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
        assert_eq!(lamp.resting_face(local_down).name, "base");

        resolve_floor_collision(&mut transform, &mut lamp);

        let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
        let contact = transform.transform_point(lamp.support(local_down));
        assert!(
            contact.y >= FLOOR_Y - 1e-3,
            "основание лампы провалилось сквозь пол: contact.y={}",
            contact.y
        );
    }

    /// Тот же класс бага для стола: низ столешницы и низ каждой из четырёх
    /// ножек-цилиндров — тоже разные грани с нормалью `NEG_Y` на разных
    /// высотах; опорной должна быть грань ножки, а не столешницы.
    #[test]
    fn table_settles_on_legs_not_tabletop() {
        use crate::table::TableTovar;
        let mut table = TableTovar::standard(8.0);
        let mut transform = Transform::from_xyz(0.0, 0.05, 0.0);
        table.body_mut().linear_velocity = Vec3::new(0.0, -3.0, 0.0);

        let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
        assert_eq!(table.resting_face(local_down).name, "leg");

        resolve_floor_collision(&mut transform, &mut table);

        let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
        let contact = transform.transform_point(table.support(local_down));
        assert!(
            contact.y >= FLOOR_Y - 1e-3,
            "стол провалился сквозь пол: contact.y={}",
            contact.y
        );
    }

    /// Регрессия: лампа, лежащая на боку так, что её длинная ось (стойка +
    /// плафон) почти сонаправлена с мировой X, не должна проваливаться под
    /// пол и не должна «прилипать» намертво к текущему положению. Раньше
    /// боковые грани-сегменты цилиндра-стойки (многогранная аппроксимация
    /// круглой поверхности) участвовали в поиске опорной грани наравне с
    /// настоящими плоскими гранями: при определённом угле поворота один из
    /// сегментов оказывался почти перпендикулярен направлению падения,
    /// resting_face принимала его за плоскую опору, и resolve_floor_collision
    /// каждый кадр подгоняла тело обратно к этому сегменту — отменяя
    /// вращение от манипулятора и проваливая объект на глубину, которая
    /// зависела от грубости многогранника, а не от истинной геометрии
    /// цилиндра.
    #[test]
    fn lamp_lying_on_side_can_still_be_rotated_by_manipulate() {
        use crate::lamp::LampTovar;
        let mut lamp = LampTovar::standard(3.0);
        // Чуть меньше 90° вокруг Z — "докатившаяся" почти на бок лампа,
        // длинная часть почти вдоль мировой X, как после реального падения.
        let mut transform = Transform::from_xyz(0.0, 0.5, 0.0)
            .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2 * 0.97));

        let dt = 1.0 / 60.0;
        for i in 0..180 {
            lamp.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = lamp.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
            }
            let body = lamp.body();
            if body.angular_velocity.length_squared() > 1e-10 {
                transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                    * transform.rotation)
                    .normalize();
            }
            transform.translation += body.linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut lamp);

            // Объект не должен провалиться под пол на любом кадре.
            let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
            let contact = transform.transform_point(lamp.support(local_down));
            assert!(
                contact.y >= FLOOR_Y - 1e-3,
                "лампа провалилась сквозь пол на кадре {i}: contact.y={}",
                contact.y
            );

            if i == 60 {
                // Манипулятор пытается перевернуть лампу вокруг мировой X —
                // именно та ось, что сонаправлена с длинной частью лампы.
                lamp.manipulate(ManipulateConditions::for_face_turn(Vec3::X, 4.0));
            }
            if lamp.body().active_manipulation.is_some() {
                apply_manipulation_torque(&mut lamp, dt);
            }
        }

        // Манипулятор должен был реально повернуть тело — угол между
        // положением до и после манипуляции заметно отличен от нуля,
        // а не «отменён» выравниванием на плоский покой.
        let rotated_x = transform.rotation * Vec3::X;
        assert!(
            rotated_x.dot(Vec3::X) < 0.9,
            "лампа не провернулась манипулятором: rotated_x={rotated_x:?}"
        );
    }
}
