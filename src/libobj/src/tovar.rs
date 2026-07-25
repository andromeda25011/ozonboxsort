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
    /// в [`Tovar::support_points`]: цилиндр, лежащий на боку, физически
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

/// Допуск по глубине для [`Tovar::support_points`] и [`resolve_floor_collision`]:
/// точки манифолда контакта, лежащие не глубже этого порога от самой
/// глубокой точки, считаются реально касающимися пола на этом кадре.
const FLAT_REST_EPSILON: f32 = 0.02;

/// Минимальный косинус угла между нормалью грани и направлением «вниз»,
/// при котором грань вообще может считаться плоско лежащей на полу (см.
/// [`Tovar::support_points`]). Без этой проверки у почти вертикальной
/// боковой грани, которую малый наклон тела сделал случайно почти
/// горизонтальной по высоте вершин, — например, торец одиночного
/// цилиндра, лежащего на боку, — вершины ошибочно считались бы манифолдом
/// контакта, хотя сама грань пол не касается.
pub(crate) const FLAT_REST_MIN_COS: f32 = 0.966; // ~15°

/// Допуск по `normal.dot(dir)` для [`Tovar::support_points`]: грани, чья
/// нормаль отличается от самой выровненной вниз не более чем на этот
/// допуск, считаются равноправными кандидатами на манифолд контакта.
/// Нужен, потому что нормали граней точных примитивов (кубоид, цилиндр)
/// совпадают или различаются на пренебрежимо малую погрешность чисел с
/// плавающей точкой, а не почти совпадают — строгое равенство было бы
/// хрупким.
const RESTING_FACE_NORMAL_EPSILON: f32 = 1e-4;

/// Допуск по глубине точек манифолда составного тела (см.
/// [`crate::composite::CompositeBody::support_points`]) — как
/// [`FLAT_REST_EPSILON`], но нужен отдельным именем в другом модуле для
/// той же роли: среди точек контакта разных примитивов составного тела
/// (например, 4 ножки стола и его столешница) реально касающимися пола
/// на этом кадре считаются только те, что не глубже этого порога от
/// самой глубокой.
pub(crate) const COMPOSITE_CONTACT_DEPTH_EPSILON: f32 = FLAT_REST_EPSILON;

/// Число проходов последовательного импульса по манифолду контакта за
/// кадр (см. [`resolve_floor_collision`]). Один проход по нескольким
/// точкам не сходится: импульс, гасящий нормальную скорость в одной
/// точке, создаёт угловую скорость, которая снова даёт ненулевую
/// нормальную скорость в остальных точках — тело раскачивается вместо
/// того чтобы успокоиться. Несколько проходов (Gauss-Seidel) — стандартное
/// решение в impulse-based физике: с каждым проходом остаточное нарушение
/// уменьшается на порядок, и через MANIFOLD_ITERATIONS итераций скорость
/// во всех точках манифолда сходится к нулевой нормальной составляющей.
const MANIFOLD_ITERATIONS: usize = 8;

/// Предел прироста угловой скорости за кадр от опрокидывающего момента
/// (см. [`tipping_angular_acceleration`]), рад/с. У лёгких и тонких тел
/// момент инерции по толщине очень мал, и тот же момент силы тяжести даёт
/// непропорционально большое угловое ускорение — без ограничения
/// опрокидывание выглядело бы как резкий рывок вместо плавного заваливания.
const MAX_TIPPING_ANGULAR_SPEED_DELTA: f32 = 3.0;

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

    /// Все точки контакта объекта с полом в направлении `dir` (локальные
    /// координаты «вниз») — манифолд, а не одна экстраполированная грань.
    ///
    /// Реализация по умолчанию годится для простых многогранных тел
    /// (параллелограмм): среди граней, чья нормаль наиболее совпадает с
    /// `dir` (`normal.dot(dir)` максимален, с допуском
    /// [`RESTING_FACE_NORMAL_EPSILON`] на числовую погрешность), берутся
    /// все вершины всех таких граней. Для честно лежащей плашмя коробки
    /// это даёт все 4 угла нижней грани сразу — именно ими она касается
    /// пола одновременно, а не одной вершиной, как [`Self::support`].
    ///
    /// Составные тела с несколькими независимыми опорами — переопределяют:
    /// у стола 4 ножки касаются пола одновременно, у лампы — основание и
    /// плафон разного сечения тоже могут касаться одновременно, лёжа на
    /// боку. Раньше вместо манифолда была `resting_face`, выбирающая ОДНУ
    /// грань и жёстко выравнивающая по ней всё тело — это давало три
    /// разных бага:
    /// - стол/лампа переставали поворачиваться манипулятором: как только
    ///   тело оказывалось в «плоском покое» на одной грани (например,
    ///   одна нога стола или основание лампы), `resolve_floor_collision`
    ///   каждый кадр довыравнивала нормаль именно этой грани обратно к
    ///   `NEG_Y`, откатывая любой поворот, который манипулятор успевал
    ///   придать за кадр;
    /// - у лампы «меньшее основание» (плафон, сечение меньше основания)
    ///   при выравнивании по грани основания повисало в воздухе:
    ///   выравнивание по одной грани не могло учесть, что вторая опора
    ///   (плафон) находится на другой высоте из-за разного сечения.
    ///
    /// Импульсное разрешение контакта в [`resolve_floor_collision`] теперь
    /// проходит по каждой точке манифолда последовательно — это то же
    /// самое, что происходит в классических impulse-based движках с
    /// несколькими точками контакта: несколько итераций за кадр вместо
    /// одной привилегированной грани.
    ///
    /// Точки с координатами, аппроксимирующими изогнутую поверхность
    /// (боковина цилиндра, [`Face::curved_approximation`]), в манифолд не
    /// входят: цилиндр на боку касается пола линией по образующей, и одной
    /// аналитической точки для этого достаточно ([`Self::support`]); учёт
    /// граней-сегментов аппроксимации приводил бы к тем же проблемам, что
    /// решил переход от одной грани к манифолду — только на уровне
    /// дискретизации кривизны.
    ///
    /// Если ни одна плоская грань не смотрит вниз хотя бы примерно
    /// ([`FLAT_REST_MIN_COS`]) — например, одиночный цилиндр лежит на боку,
    /// и обе его плоские грани (торцы) в этот момент вертикальны, —
    /// манифолд из одной грани был бы физически неверным (грань «с ребра»,
    /// не то, чем объект касается пола). В этом случае возвращается
    /// единственная аналитическая точка опоры ([`Self::support`]) — тот же
    /// точечный контакт, что и раньше для некасающихся плашмя тел.
    ///
    /// Среди вершин граней, прошедших проверку по нормали, дальше остаются
    /// только те, что близки к самой глубокой (в пределах
    /// [`FLAT_REST_EPSILON`]) — иначе, например, у стола низ столешницы
    /// имеет ту же нормаль `NEG_Y`, что и торцы ножек, но находится
    /// заметно выше их и не должен считаться точкой контакта.
    fn support_points(&self, dir: Vec3) -> Vec<Vec3> {
        let flat_faces = self.faces().iter().filter(|f| !f.curved_approximation);
        let best_normal_alignment = flat_faces
            .clone()
            .map(|f| f.normal.dot(dir))
            .fold(f32::MIN, f32::max);
        if best_normal_alignment < FLAT_REST_MIN_COS {
            return vec![self.support(dir)];
        }
        let candidates: Vec<Vec3> = flat_faces
            .filter(|f| best_normal_alignment - f.normal.dot(dir) <= RESTING_FACE_NORMAL_EPSILON)
            .flat_map(|f| f.vertices)
            .collect();
        let deepest = candidates
            .iter()
            .copied()
            .map(|v| v.dot(dir))
            .fold(f32::MIN, f32::max);
        candidates
            .into_iter()
            .filter(|v| deepest - v.dot(dir) <= FLAT_REST_EPSILON)
            .collect()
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
        resolve_floor_collision(&mut *transform, &mut *tovar, dt);
    }
}

/// Применяет активную манипуляцию (если она есть): угловая скорость
/// удерживается равной `conditions.angular_speed` вокруг мировой оси
/// `conditions.axis`, пока манипуляция не истекла, и жёстко обнуляется
/// в момент истечения.
///
/// Скорость задаётся напрямую, а не через момент и инерцию тела: манипулятор
/// разворачивает товар как внешнее устройство, поэтому один и тот же вызов
/// `manipulate` должен вращать любой товар одинаково быстро, независимо от
/// его массы и формы. (Раньше угловая скорость набиралась через
/// α = τ / [`Tovar::moment_of_inertia`] — и у лёгкого тонкого товара вроде
/// конверта момент инерции на порядки меньше, чем у полноценной коробки, так
/// что тот же момент раскручивал его до предельной скорости почти
/// мгновенно, рывком, тогда как коробка — заметно медленнее.)
///
/// Жёсткий стоп по истечении манипуляции нужен потому, что не любое тело
/// теряет вращение через контакт с полом: цилиндр, лежащий на боку, при
/// вращении вокруг своей оси симметрии не меняет высоту точки контакта —
/// импульсная формула в [`resolve_floor_collision`] почти не получает
/// нормальной составляющей скорости и не гасит такое вращение. Раньше
/// после окончания манипуляции скорость оставалась как есть и гасла лишь
/// экспоненциально демпфированием (несколько секунд), поэтому цилиндр
/// продолжал крутиться и медленно затухал вместо мгновенной остановки.
pub(crate) fn apply_manipulation_torque<T: Tovar>(tovar: &mut T, dt: f32) {
    let Some(mut manipulation) = tovar.body().active_manipulation.clone() else {
        return;
    };

    let axis = manipulation.conditions.axis.normalize_or_zero();
    manipulation.elapsed += dt;
    let finished = manipulation.elapsed >= manipulation.conditions.duration;

    let body = tovar.body_mut();
    body.angular_velocity = if finished {
        Vec3::ZERO
    } else {
        axis * manipulation.conditions.angular_speed
    };
    body.active_manipulation = if finished { None } else { Some(manipulation) };
}

/// Разрешение столкновения объекта с полом `y = FLOOR_Y`.
///
/// Опорная точка (для проверки проникновения и выталкивания) — самая
/// глубокая точка манифолда [`Tovar::support_points`] в направлении «вниз»
/// (в локальных координатах — `R⁻¹·(−Y)`). Если она не ниже пола —
/// столкновения нет.
///
/// Дальше разрешение идёт по каждой точке манифолда, находящейся не
/// глубже [`FLAT_REST_EPSILON`] от самой глубокой (то есть реально
/// участвующей в контакте на этом кадре), последовательным импульсом —
/// как в классических impulse-based движках с несколькими точками
/// контакта: одна и та же формула
///
/// ```text
/// j = −(1 + e)·(v_p·n) / (1/m + n·(((r×n)/I)×r))
/// ```
///
/// применяется к каждой точке по очереди, и результат (изменение
/// `linear_velocity`/`angular_velocity`) учитывается при расчёте
/// следующей точки в том же кадре. Для одной точки (обычный точечный
/// контакт — угол, ребро, цилиндр на боку) манифолд состоит из одного
/// элемента, и это ровно старая формула без изменений.
///
/// (Раньше вместо манифолда была `resting_face`, выбиравшая ОДНУ грань:
/// нормаль выравнивалась точно к `−Y`, а угловая скорость обнулялась
/// целиком. Для тел с несколькими независимыми опорами разного размера
/// (стол на 4 ножках, лампа с основанием и плафоном разного сечения) это
/// было физически неверно — выравнивание по одной опоре либо проваливало
/// остальные под пол, либо оставляло их висеть в воздухе, а обнуление
/// угловой скорости каждый кадр перебивало любой поворот от манипулятора,
/// не давая телу довернуться дальше текущего положения.)
///
/// Пока манипуляция активна ([`RigidBody::active_manipulation`]),
/// гашение угловой скорости через контакт с полом полностью
/// отключается — остаётся только выталкивание из-под пола по глубине и
/// остановка падения (`linear_velocity.y` не даём уйти в минус). Манипулятор
/// — внешнее устройство; ему не имеет смысла соревноваться с гравитационной
/// стабилизацией за одно и то же поле `angular_velocity` в одном кадре, а
/// раньше как раз это и происходило: манипулятор выставлял скорость,
/// гашение немедленно её частично или полностью стирало, и тело не могло
/// провернуться дальше положения, в котором уже доставало до плоской опоры.
/// Линейную скорость падения гасить всё равно нужно: если оставить её
/// расти без ограничения все кадры манипуляции (гравитация продолжает
/// работать, а обычная стабилизация выключена), то в момент, когда
/// манипуляция закончится и импульсная формула снова начнёт действовать,
/// накопленный запас `linear_velocity.y` даёт непропорционально сильный
/// удар — резкий скачок угловой скорости на первом же кадре после
/// manipulate вместо ожидаемого покоя.
pub(crate) fn resolve_floor_collision<T: Tovar>(transform: &mut Transform, tovar: &mut T, dt: f32) {
    let local_down = (transform.rotation.inverse() * Vec3::NEG_Y).normalize_or_zero();
    let manifold = tovar.support_points(local_down);
    let deepest_local = manifold
        .iter()
        .copied()
        .max_by(|a, b| a.dot(local_down).partial_cmp(&b.dot(local_down)).unwrap())
        .expect("манифолд контакта не может быть пустым");
    let deepest_y = transform.transform_point(deepest_local).y;
    if deepest_y >= FLOOR_Y {
        return;
    }

    transform.translation.y += FLOOR_Y - deepest_y;

    if tovar.body().active_manipulation.is_some() {
        // Манипулятор ведёт вращение сам — угловую скорость не гасим и не
        // выравниваем её. Но линейную скорость падения всё равно нужно
        // остановить: иначе за время манипуляции (несколько кадров без
        // гашения) гравитация копит в `linear_velocity.y` большую
        // скорость, и как только манипуляция закончится и разрешение
        // контакта снова начнёт работать по обычной импульсной формуле,
        // этот накопленный запас даёт непропорционально сильный удар —
        // резкий скачок угловой скорости на первом же кадре после
        // manipulate вместо ожидаемого покоя.
        tovar.body_mut().linear_velocity.y = tovar.body().linear_velocity.y.max(0.0);
        return;
    }

    let deepest_alignment = deepest_local.dot(local_down);
    let contact_points: Vec<Vec3> = manifold
        .into_iter()
        .filter(|p| deepest_alignment - p.dot(local_down) <= FLAT_REST_EPSILON)
        .collect();

    // Опрокидывающий момент: если центр масс (начало локальных координат)
    // не проецируется внутрь опорного многоугольника контактных точек,
    // тело физически неустойчиво на этой грани — сила тяжести создаёт
    // момент относительно ближайшего края опоры, и тело должно
    // опрокидываться, а не «замирать» на грани только потому, что её
    // нормаль случайно оказалась близко к вертикали. Без этого момента
    // тонкий объект (конверт, толщина ≪ ширины), упавший почти на ребро,
    // мог целиком остановиться на этом ребре: контактные импульсы гасят
    // угловую скорость до нуля независимо от того, устойчиво ли это
    // положение — единственный источник вращения в системе.
    let tipping =
        tipping_angular_acceleration(&contact_points, local_down, transform.rotation, tovar, dt);
    if let Some(delta) = tipping {
        tovar.body_mut().angular_velocity += delta;
    }
    let is_stable = tipping.is_none();

    let normal = Vec3::Y;
    // Несколько проходов по манифолду (Gauss-Seidel) — см. MANIFOLD_ITERATIONS:
    // один проход по нескольким точкам не сходится, каждая точка гасит свою
    // нормальную скорость, но создаёт угловую, которая нарушает уже
    // погашенные точки.
    for _ in 0..MANIFOLD_ITERATIONS {
        for &contact_local in &contact_points {
            let r = transform.rotation * contact_local;
            let v_contact = {
                let body = tovar.body();
                body.linear_velocity + body.angular_velocity.cross(r)
            };
            let normal_speed = v_contact.dot(normal);
            if normal_speed >= 0.0 {
                continue; // эта точка контакта уже расходится
            }

            // Медленное сближение гасим полностью (объект «ложится» на пол).
            let e = if -normal_speed < RESTING_SPEED {
                0.0
            } else {
                RESTITUTION
            };

            let rxn = r.cross(normal);
            let (angular_term, inertia) = if rxn.length_squared() > 1e-10 {
                // Ось rxn — в мировых координатах, а тензор инерции всех
                // тел — диагональный в локальных: ось переводится в
                // локальную систему поворотом тела, иначе для повёрнутого
                // тела инерция берётся вокруг не той оси.
                let axis_local = transform.rotation.inverse() * rxn.normalize();
                let inertia = tovar.moment_of_inertia(axis_local);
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
    }

    // Секвенциальный (Gauss-Seidel) импульс по нескольким точкам одного
    // твёрдого тела численно не сходится точно к нулевой нормальной
    // скорости в каждой точке одновременно — после MANIFOLD_ITERATIONS
    // проходов обычно остаётся небольшая систематическая невязка
    // (линейная и угловая скорость малы, но не нулевые), которая иначе
    // копится кадр за кадром и медленно «поднимает» лежащее тело. Для
    // настоящего плоского покоя (манифолд из ≥2 точек, то есть тело
    // действительно лежит гранью/несколькими опорами, а не одной точкой,
    // И геометрически устойчиво — центр масс над опорой) остаточная
    // скорость ниже RESTING_SPEED обнуляется явно: на этом масштабе она
    // уже не физический сигнал, а погрешность накопления импульсов. Если
    // тело неустойчиво (`!is_stable`), clamp не применяется — угловой
    // скорости от опрокидывающего момента дают возможность накопиться,
    // а не гасят её здесь же на месте.
    if contact_points.len() >= 2 && is_stable {
        let body = tovar.body_mut();
        if body.linear_velocity.y.abs() < RESTING_SPEED {
            body.linear_velocity.y = 0.0;
        }
        if body.angular_velocity.length() < RESTING_SPEED {
            body.angular_velocity = Vec3::ZERO;
        }
    }
}

/// Момент силы тяжести относительно опорного многоугольника контактных
/// точек: `None`, если центр масс (начало локальных координат тела)
/// проецируется внутрь этого многоугольника вдоль `local_down` (тело
/// статически устойчиво на этой опоре — сила тяжести не создаёт
/// опрокидывающего момента). Иначе — `Some(Δω)`, приращение угловой
/// скорости за шаг `dt` от момента `τ = r × (m·g)`, где `r` — плечо от
/// ближайшей к проекции центра масс точки/ребра опоры до центра масс;
/// величина ограничена [`MAX_TIPPING_ANGULAR_SPEED_DELTA`] за кадр — у
/// лёгких тонких тел момент инерции по толщине очень мал, и без предела
/// то же самое τ давало бы визуально резкий рывок вместо плавного заваливания.
///
/// Меньше 2 контактных точек — не грань, momentum здесь не применяется:
/// для одной точки (угол/ребро) переворот уже управляется обычной
/// импульсной формулой с плечом в основном разрешении столкновения.
///
/// Для 2 точек устойчивость проверяется как «проекция центра масс лежит
/// на отрезке между ними» (в пределах допуска), для ≥3 — как «проекция
/// центра масс находится по внутреннюю сторону от всех рёбер выпуклой
/// оболочки в плоскости, перпендикулярной `local_down`». Обе проверки
/// используют одну и ту же пару ортогональных осей `u, v` (базис
/// плоскости опоры), которую даёт [`support_plane_basis`].
fn tipping_angular_acceleration<T: Tovar>(
    contact_points: &[Vec3],
    local_down: Vec3,
    rotation: Quat,
    tovar: &T,
    dt: f32,
) -> Option<Vec3> {
    if contact_points.len() < 2 {
        return None;
    }

    let (u, v) = support_plane_basis(local_down);
    // Центр масс — начало локальных координат по построению CompositeBody
    // и ParallelogramTovar/CylinderTovar (центр масс всегда в нуле).
    let com_2d = Vec2::ZERO;
    let points_2d: Vec<Vec2> = contact_points
        .iter()
        .map(|p| Vec2::new(p.dot(u), p.dot(v)))
        .collect();

    // Ближайшая точка на границе опоры к проекции центра масс — и флаг,
    // снаружи ли центр масс. Для 2 точек граница — сам отрезок между ними;
    // для ≥3 — рёбра выпуклой оболочки, приближённые здесь центроидным
    // многоугольником точек в порядке обхода (манифолды здесь малы и
    // почти всегда уже выпуклы по построению — все точки одного примитива
    // или одной грани).
    let (closest_on_edge, outside) = if points_2d.len() == 2 {
        let a = points_2d[0];
        let b = points_2d[1];
        let ab = b - a;
        let len2 = ab.length_squared();
        let closest = if len2 < 1e-12 {
            a
        } else {
            let t = ((com_2d - a).dot(ab) / len2).clamp(0.0, 1.0);
            a + ab * t
        };
        // «Внутри» отрезка — центр масс не дальше FLAT_REST_EPSILON от
        // самой линии (тело балансирует вдоль неё, а не только в торцах).
        let outside = com_2d.distance(closest) > FLAT_REST_EPSILON;
        (closest, outside)
    } else {
        let centroid = points_2d.iter().copied().sum::<Vec2>() / points_2d.len() as f32;
        let mut ordered = points_2d.clone();
        ordered.sort_by(|a, b| {
            let angle_a = (*a - centroid).to_angle();
            let angle_b = (*b - centroid).to_angle();
            angle_a.partial_cmp(&angle_b).unwrap()
        });

        let mut outside = false;
        let mut best_edge: Option<(Vec2, Vec2)> = None;
        let mut best_dist = f32::MAX;
        for i in 0..ordered.len() {
            let a = ordered[i];
            let b = ordered[(i + 1) % ordered.len()];
            let edge = b - a;
            let to_com = com_2d - a;
            // Знак внешнего произведения: если для какого-то ребра центр
            // масс справа от направления обхода — он вне многоугольника.
            let cross = edge.x * to_com.y - edge.y * to_com.x;
            if cross < 0.0 {
                outside = true;
            }
            let len2 = edge.length_squared();
            let t = if len2 < 1e-12 {
                0.0
            } else {
                (to_com.dot(edge) / len2).clamp(0.0, 1.0)
            };
            let closest = a + edge * t;
            let dist = com_2d.distance(closest);
            if dist < best_dist {
                best_dist = dist;
                best_edge = Some((a, b));
            }
        }
        let closest = best_edge
            .map(|(a, b)| {
                let edge = b - a;
                let len2 = edge.length_squared();
                let t = if len2 < 1e-12 {
                    0.0
                } else {
                    ((com_2d - a).dot(edge) / len2).clamp(0.0, 1.0)
                };
                a + edge * t
            })
            .unwrap_or(centroid);
        (closest, outside)
    };

    if !outside {
        return None;
    }

    // Плечо от края опоры до центра масс: считается в локальных
    // координатах (лежит в плоскости опоры — компонента вдоль local_down
    // нулевая), затем переводится поворотом тела в мировые — сила тяжести
    // мировая, и приращение угловой скорости тоже прикладывается к
    // мировой ω, поэтому векторное произведение обязано считаться в одной
    // системе. Плоскость опоры перпендикулярна local_down, значит после
    // поворота плечо горизонтально в мире — ровно горизонтальное смещение
    // центра масс от края опоры. Момент τ = r × F относительно края:
    // сила тяжести действует в центре масс, значит момент относительно
    // точки опоры равен смещению центра масс от этой точки, помноженному
    // на вес F = mass·g.
    let r_local = -((closest_on_edge.x - com_2d.x) * u + (closest_on_edge.y - com_2d.y) * v);
    let r = rotation * r_local;
    let weight = Vec3::NEG_Y * GRAVITY * tovar.mass();
    let torque = r.cross(weight);
    if torque.length_squared() < 1e-12 {
        return None;
    }
    // Ось момента — мировая; тензор инерции локальный, ось переводится.
    let inertia = tovar
        .moment_of_inertia(rotation.inverse() * torque.normalize())
        .max(1e-6);
    let delta = torque / inertia * dt;
    let delta = if delta.length() > MAX_TIPPING_ANGULAR_SPEED_DELTA {
        delta.normalize() * MAX_TIPPING_ANGULAR_SPEED_DELTA
    } else {
        delta
    };
    Some(delta)
}

/// Два взаимно перпендикулярных орта, образующих вместе с `dir` правый
/// базис — оси плоскости, перпендикулярной `dir` (плоскости опоры).
fn support_plane_basis(dir: Vec3) -> (Vec3, Vec3) {
    let helper = if dir.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let u = dir.cross(helper).normalize_or_zero();
    let v = dir.cross(u);
    (u, v)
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

        let dt = 1.0 / 60.0;
        resolve_floor_collision(&mut transform, &mut t, dt);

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

            resolve_floor_collision(&mut transform, &mut t, dt);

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
    fn support_points_manifold_matches_floor_face_not_opposite() {
        // Коробка честно лежит плашмя на грани "front" (нормаль +Z в
        // локальных координатах, повёрнута так, что смотрит вниз).
        // Манифолд контакта должен состоять из всех 4 вершин этой грани,
        // а не грани "back" на противоположной стороне.
        let t = ParallelogramTovar::new(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.5, 2.0);
        let rotation = Quat::from_rotation_arc(Vec3::Z, Vec3::NEG_Y);
        let local_down = (rotation.inverse() * Vec3::NEG_Y).normalize_or_zero();
        let manifold = t.support_points(local_down);
        assert_eq!(manifold.len(), 4, "{manifold:?}");

        let front_face = t
            .faces()
            .iter()
            .find(|f| f.name == "front")
            .expect("front face exists");
        for v in &manifold {
            assert!(
                front_face.vertices.iter().any(|fv| fv.distance(*v) < 1e-5),
                "точка манифолда {v:?} не принадлежит грани front"
            );
        }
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
            resolve_floor_collision(&mut transform, &mut t, dt);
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
    /// высотах — низ основания, низ стойки, низ плафона. Манифолд контакта
    /// должен состоять из вершин основания (самой глубокой опоры), а не
    /// включать низ плафона — иначе выравнивание/выталкивание по нему
    /// проваливало бы настоящее основание глубоко под пол.
    #[test]
    fn lamp_settles_on_base_not_shade() {
        use crate::lamp::LampTovar;
        let mut lamp = LampTovar::standard(3.0);
        let mut transform = Transform::from_xyz(0.0, 0.05, 0.0);
        lamp.body_mut().linear_velocity = Vec3::new(0.0, -3.0, 0.0);
        let dt = 1.0 / 60.0;

        let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
        let manifold = lamp.support_points(local_down);
        assert!(!manifold.is_empty());
        let base_face = lamp
            .faces()
            .iter()
            .find(|f| f.name == "base" && f.normal.dot(local_down) > 0.9)
            .expect("нижняя грань основания существует");
        for v in &manifold {
            assert!(
                base_face.vertices.iter().any(|fv| fv.distance(*v) < 1e-4),
                "точка манифолда {v:?} не принадлежит нижней грани основания"
            );
        }

        resolve_floor_collision(&mut transform, &mut lamp, dt);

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
    /// высотах; манифолд контакта должен состоять из точек всех 4 ножек
    /// (по 4 точки обода нижнего торца каждой — см.
    /// `CompositeBody::support_points`), а не включать столешницу.
    #[test]
    fn table_settles_on_legs_not_tabletop() {
        use crate::table::TableTovar;
        let mut table = TableTovar::standard(8.0);
        let mut transform = Transform::from_xyz(0.0, 0.05, 0.0);
        table.body_mut().linear_velocity = Vec3::new(0.0, -3.0, 0.0);
        let dt = 1.0 / 60.0;

        let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
        let manifold = table.support_points(local_down);
        // 4 ножки, каждая стоит на торце — по 4 точки обода торца.
        assert_eq!(manifold.len(), 16, "{manifold:?}");
        // Все точки манифолда должны быть на одной глубине (все 4 ножки
        // одинаковой высоты) — если бы столешница попала в манифолд, её
        // точки были бы заметно выше (менее глубоко в направлении dir).
        let depths: Vec<f32> = manifold.iter().map(|v| v.dot(local_down)).collect();
        let spread = depths.iter().cloned().fold(f32::MIN, f32::max)
            - depths.iter().cloned().fold(f32::MAX, f32::min);
        assert!(
            spread < 1e-3,
            "точки манифолда на разной глубине: {depths:?}"
        );

        resolve_floor_collision(&mut transform, &mut table, dt);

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
            resolve_floor_collision(&mut transform, &mut lamp, dt);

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

    /// Регрессия: стол, стоящий нормально на 4 ножках, вообще не
    /// поворачивался манипулятором вокруг мировой оси X. Раньше
    /// `resting_face` выбирала опорную грань одной конкретной ножки;
    /// каждый кадр это доворачивало тело обратно на эту одну ножку и
    /// обнуляло угловую скорость, откатывая любой поворот от
    /// манипулятора. Приоритет манипулятора над стабилизацией
    /// (resolve_floor_collision не гасит вращение, пока активна
    /// манипуляция) должен снять эту блокировку.
    #[test]
    fn table_can_be_rotated_by_manipulate_around_x() {
        use crate::table::TableTovar;
        let mut table = TableTovar::standard(8.0);
        let mut transform = Transform::from_xyz(0.0, 0.35, 0.0);

        let dt = 1.0 / 60.0;
        // Даём столу осесть на пол.
        for _ in 0..60 {
            table.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = table.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
            }
            transform.translation += table.body().linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut table, dt);
        }
        let settled_y = transform.translation.y;

        table.manipulate(ManipulateConditions::for_face_turn(Vec3::X, 4.0));
        for _ in 0..90 {
            table.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = table.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                if body.active_manipulation.is_none() {
                    body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
                }
            }
            apply_manipulation_torque(&mut table, dt);
            let body = table.body();
            if body.angular_velocity.length_squared() > 1e-10 {
                transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                    * transform.rotation)
                    .normalize();
            }
            transform.translation += body.linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut table, dt);
        }

        // Вращение вокруг X не меняет сам вектор X — проверяем Y
        // (нормаль столешницы), который при повороте вокруг X обязан
        // отклониться от вертикали, если стол реально провернулся.
        let rotated_y = transform.rotation * Vec3::Y;
        assert!(
            rotated_y.dot(Vec3::Y) < 0.9,
            "стол не повернулся манипулятором вокруг X: rotated_y={rotated_y:?}, settled_y={settled_y}"
        );
    }

    /// Регрессия: лампа, стоящая нормально вертикально (не на боку), не
    /// поворачивалась манипулятором вокруг мировой оси Y — то есть именно
    /// той оси, что сонаправлена с направлением от меньшего основания
    /// (плафона) к большему (основанию). Та же причина, что и у стола:
    /// стабилизация плоского покоя каждый кадр гасила угловую скорость,
    /// заданную манипулятором.
    #[test]
    fn lamp_standing_upright_can_be_rotated_around_its_own_axis() {
        use crate::lamp::LampTovar;
        let mut lamp = LampTovar::standard(3.0);
        let mut transform = Transform::from_xyz(0.0, 0.65, 0.0);

        let dt = 1.0 / 60.0;
        for _ in 0..60 {
            lamp.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = lamp.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
            }
            transform.translation += lamp.body().linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut lamp, dt);
        }

        lamp.manipulate(ManipulateConditions::for_face_turn(Vec3::Y, 4.0));
        for _ in 0..90 {
            lamp.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = lamp.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                if body.active_manipulation.is_none() {
                    body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
                }
            }
            apply_manipulation_torque(&mut lamp, dt);
            let body = lamp.body();
            if body.angular_velocity.length_squared() > 1e-10 {
                transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                    * transform.rotation)
                    .normalize();
            }
            transform.translation += body.linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut lamp, dt);
        }

        let rotated_x = transform.rotation * Vec3::X;
        assert!(
            rotated_x.dot(Vec3::X) < 0.9,
            "лампа не повернулась манипулятором вокруг своей оси: rotated_x={rotated_x:?}"
        );
    }

    /// Регрессия: лампа, лежащая на боку, при оседании иногда «застревала»
    /// в положении, где грань основания выровнена идеально горизонтально,
    /// а плафон (меньшее по сечению основание) остаётся висеть в воздухе
    /// — потому что старая стабилизация выравнивала тело только по ОДНОЙ
    /// грани и не учитывала вторую опору другого сечения. С манифолдом из
    /// нескольких точек контакт должен учитывать обе опоры сразу, и
    /// зазор под плафоном быть не должен на протяжении оседания.
    #[test]
    fn lamp_lying_on_side_does_not_leave_shade_floating() {
        use crate::lamp::LampTovar;
        let mut lamp = LampTovar::standard(3.0);
        let mut transform = Transform::from_xyz(0.0, 0.5, 0.0)
            .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2 * 0.99));

        let dt = 1.0 / 60.0;
        for i in 0..300 {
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
            resolve_floor_collision(&mut transform, &mut lamp, dt);

            // На последних кадрах (тело уже осело) все точки манифолда
            // контакта должны быть у пола, а не только одна опора с
            // другой висящей в воздухе.
            if i >= 250 {
                let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
                let manifold = lamp.support_points(local_down);
                let heights: Vec<f32> = manifold
                    .iter()
                    .map(|&p| transform.transform_point(p).y)
                    .collect();
                let min_h = heights.iter().copied().fold(f32::MAX, f32::min);
                let max_h = heights.iter().copied().fold(f32::MIN, f32::max);
                assert!(
                    max_h - min_h < 0.05,
                    "на кадре {i} часть опоры лампы висит в воздухе: heights={heights:?}"
                );
            }
        }
    }

    /// Регрессия: цилиндр, лежащий на боку, при manipulate-повороте вокруг
    /// своей оси симметрии (Y) продолжал вращаться и медленно затухал
    /// демпфированием после окончания манипуляции, вместо жёсткой
    /// остановки. apply_manipulation_torque теперь обнуляет угловую
    /// скорость в момент истечения манипуляции.
    #[test]
    fn manipulation_stops_angular_velocity_hard_on_finish() {
        let mut t = ParallelogramTovar::new(Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.5, 2.0);
        t.manipulate(ManipulateConditions {
            axis: Vec3::Y,
            angular_speed: 4.0,
            duration: 0.1,
        });

        apply_manipulation_torque(&mut t, 0.05);
        assert!((t.body().angular_velocity.length() - 4.0).abs() < 1e-5);

        // Кадр, на котором манипуляция истекает.
        apply_manipulation_torque(&mut t, 0.06);
        assert!(t.body().active_manipulation.is_none());
        assert_eq!(
            t.body().angular_velocity,
            Vec3::ZERO,
            "угловая скорость должна обнуляться жёстко, а не гаситься демпфированием"
        );
    }

    /// Тот же жёсткий стоп в полном интеграционном сценарии: цилиндр
    /// лежит на боку (поворот на 90° вокруг Z ставит его ось симметрии,
    /// локальную Y, вдоль мировой X), манипулятор крутит его вокруг этой
    /// же мировой оси X — то есть вокруг его собственной оси симметрии.
    /// Такое вращение не меняет высоту точки контакта, поэтому импульсная
    /// формула твёрдого тела почти не реагирует на него (нормальная
    /// составляющая скорости в точке контакта близка к нулю), и раньше
    /// единственным тормозом было экспоненциальное демпфирование —
    /// несколько секунд до остановки вместо мгновенной. Проверяем сразу
    /// после кадра, на котором manipulate истекает — до того, как
    /// последующее свободное падение и новый удар о пол успеют снова
    /// сообщить телу небольшое вращение (это отдельная, ожидаемая физика,
    /// а не то, что здесь проверяется).
    #[test]
    fn cylinder_lying_on_side_stops_hard_after_manipulate_around_symmetry_axis() {
        use crate::cylinder::CylinderTovar;
        let mut cyl = CylinderTovar::new(0.4, 1.0, 2.0);
        // Поворот на 90° вокруг Z — цилиндр лежит на боку, ось симметрии
        // (локальная Y) вдоль мировой X.
        let mut transform = Transform::from_xyz(0.0, 0.4, 0.0)
            .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));

        let dt = 1.0 / 60.0;
        for _ in 0..30 {
            cyl.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = cyl.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
            }
            transform.translation += cyl.body().linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut cyl, dt);
        }

        cyl.manipulate(ManipulateConditions::for_face_turn(Vec3::X, 4.0));
        let manipulation_duration = cyl
            .body()
            .active_manipulation
            .as_ref()
            .unwrap()
            .conditions
            .duration;
        let manipulation_frames = (manipulation_duration / dt).ceil() as usize;
        for i in 0..manipulation_frames {
            cyl.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = cyl.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                if body.active_manipulation.is_none() {
                    body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
                }
            }
            apply_manipulation_torque(&mut cyl, dt);

            // Ровно тот кадр, где manipulate истекает: сразу после
            // apply_manipulation_torque угловая скорость должна быть
            // обнулена жёстко — до какого-либо столкновения с полом на
            // этом же кадре (у него своя, отдельная физика удара).
            if i == manipulation_frames - 1 {
                assert_eq!(
                    cyl.body().angular_velocity,
                    Vec3::ZERO,
                    "манипуляция истекла, но угловая скорость не обнулена жёстко: {:?}",
                    cyl.body().angular_velocity
                );
            }

            let body = cyl.body();
            if body.angular_velocity.length_squared() > 1e-10 {
                transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                    * transform.rotation)
                    .normalize();
            }
            transform.translation += body.linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut cyl, dt);
        }

        assert!(
            cyl.body().active_manipulation.is_none(),
            "манипуляция должна была завершиться"
        );
    }

    /// Регрессия: конверт (очень тонкий параллелограмм), упавший на
    /// короткое ребро почти вертикально (98% от 90°), должен опрокинуться
    /// на широкую сторону, а не остаться стоять на ребре. Раньше
    /// фиксированный допуск на «плоский покой» (FLAT_REST_MIN_COS ~15°)
    /// принимал любую грань, отклонённую от вертикали меньше чем на 15°,
    /// за устойчивую опору и обнулял угловую скорость — но для тела
    /// толщиной 1e-3 против ширины ~1 устойчивое стояние на ребре
    /// физически возможно только в исчезающе узком диапазоне углов.
    /// Гравитационный опрокидывающий момент (см.
    /// `tipping_angular_acceleration`) даёт вращение, когда центр масс не
    /// проецируется на опору, независимо от того, насколько «вертикальна»
    /// сама грань.
    ///
    /// Наклон 88° — вокруг Z, то есть в собственной плоскости пластины:
    /// без дополнительного возмущения центр масс проецируется ровно на
    /// линию ребра-опоры (лезвие ножа), и это неустойчивое равновесие,
    /// которое корректная физика сохраняет сколь угодно долго — падать
    /// некуда, симметрию ничто не нарушает. Реальное падение идеально
    /// симметричным не бывает, поэтому сетап дополнительно чуть наклоняет
    /// пластину вне её плоскости (0.02 рад вокруг X) — этого достаточно,
    /// чтобы опрокидывающий момент увёл её с ребра на широкую сторону.
    /// (Раньше роль этого возмущения незаметно играл баг: момент
    /// опрокидывания считался со смешением локальных и мировых координат
    /// и сам создавал ложную внеплоскостную компоненту.)
    #[test]
    fn thin_konvert_tips_over_from_edge_instead_of_balancing() {
        let mut t = ParallelogramTovar::new(Vec2::new(1.4, 0.0), Vec2::new(0.5, 0.9), 1e-3, 0.1);
        // Наклон вокруг Z — узкая короткая грань (edge_b) почти
        // вертикальна; малый наклон вокруг X — внеплоскостное возмущение.
        let mut transform = Transform::from_xyz(0.0, 0.5, 0.0).with_rotation(
            Quat::from_rotation_x(0.02) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2 * 0.98),
        );

        let dt = 1.0 / 60.0;
        for _ in 0..300 {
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
            resolve_floor_collision(&mut transform, &mut t, dt);
        }

        // "Ребром вниз" нормаль широкой стороны (front, локальная Z)
        // горизонтальна; опрокинувшись, конверт лежит плашмя, и её
        // мировая Y-компонента близка к ±1.
        let world_front_normal = transform.rotation * Vec3::Z;
        assert!(
            world_front_normal.y.abs() > 0.9,
            "конверт не опрокинулся с ребра на широкую сторону: normal={world_front_normal:?}"
        );
    }

    /// Регрессия: стол, падающий под неровным углом (не идеально на бок и
    /// не на ножки), не должен ни проваливаться сквозь пол, ни
    /// «выстреливать» вверх — раньше манифолд контакта у составных тел
    /// собирался без аналитических точек примитивов и без фильтрации по
    /// глубине, из-за чего его состав менялся почти произвольно между
    /// кадрами и impulse-solve давал то резкое выталкивание, то неверно
    /// распределённый импульс.
    #[test]
    fn table_falling_at_odd_angle_settles_without_explosive_bounce() {
        use crate::table::TableTovar;
        let mut table = TableTovar::standard(8.0);
        let mut transform = Transform::from_xyz(0.0, 0.9, 0.0).with_rotation(
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2 * 0.9) * Quat::from_rotation_x(0.15),
        );

        let dt = 1.0 / 60.0;
        let mut max_y = f32::MIN;
        for _ in 0..180 {
            table.body_mut().linear_velocity += Vec3::NEG_Y * GRAVITY * dt;
            {
                let body = table.body_mut();
                body.linear_velocity *= (1.0 - LINEAR_DAMPING * dt).max(0.0);
                body.angular_velocity *= (1.0 - ANGULAR_DAMPING * dt).max(0.0);
            }
            let body = table.body();
            if body.angular_velocity.length_squared() > 1e-10 {
                transform.rotation = (Quat::from_scaled_axis(body.angular_velocity * dt)
                    * transform.rotation)
                    .normalize();
            }
            transform.translation += body.linear_velocity * dt;
            resolve_floor_collision(&mut transform, &mut table, dt);

            let local_down = transform.rotation.inverse() * Vec3::NEG_Y;
            let contact = transform.transform_point(table.support(local_down));
            assert!(
                contact.y >= FLOOR_Y - 1e-2,
                "стол провалился сквозь пол: contact.y={}",
                contact.y
            );
            max_y = max_y.max(transform.translation.y);
        }

        // Стол начал падение с translation.y=0.9; после оседания он не
        // должен когда-либо подскочить заметно выше начальной высоты —
        // это и был бы симптом «выталкивания с силой».
        assert!(
            max_y < 1.0,
            "стол подскочил выше начальной высоты падения: max_y={max_y}"
        );
    }
}
