//! Инфраструктура составных товаров: объект собирается из нескольких
//! примитивов ([`Primitive`] — параллелепипеды и цилиндры), а физика
//! составного тела считается по «сложным» формулам:
//!
//! - масса распределяется по примитивам пропорционально их объёмам,
//!   общий центр масс переносится в начало локальных координат;
//! - момент инерции вокруг оси `n` через центр масс — сумма собственных
//!   моментов примитивов плюс перенос по теореме Гюйгенса — Штейнера:
//!
//!   ```text
//!   I(n) = Σ [ I_i(n) + m_i·(|c_i|² − (c_i·n)²) ]
//!   ```
//!
//!   где `c_i` — смещение центра примитива от общего центра масс;
//! - для столкновений — опорная функция составного тела: максимум
//!   аналитических опорных точек примитивов (у цилиндра учитывается
//!   кривизна бока, а не вершины сегментной аппроксимации). Её использует
//!   импульсная формула удара в `tovar::resolve_floor_collision`.

use std::f32::consts::{PI, TAU};
use std::ops::Range;

use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::math::primitives::{Cuboid, Cylinder, Rectangle as RectPrimitive};
use bevy::prelude::*;

use crate::cylinder::MAX_BARCODE_ARC;
use crate::rng;
use crate::tovar::{
    random_barcode_value, Barcode, Face, COMPOSITE_CONTACT_DEPTH_EPSILON, FLAT_REST_MIN_COS,
};

/// Число сегментов аппроксимации боковой поверхности цилиндра-примитива.
const SEGMENTS: usize = 16;

/// Примитив составного тела в локальных координатах объекта.
#[derive(Debug, Clone)]
pub enum Primitive {
    /// Осевыровненный параллелепипед: центр и полуразмеры по осям.
    Cuboid { center: Vec3, half: Vec3 },
    /// Цилиндр с осью вдоль локальной Y: центр, радиус и высота.
    Cylinder {
        center: Vec3,
        radius: f32,
        height: f32,
    },
}

/// Знак `x`, но на нуле — ноль (в отличие от [`f32::signum`], который на
/// `0.0` возвращает `1.0`).
///
/// Нужен опорным функциям: у цилиндра при строго горизонтальном `dir`
/// (`dir.y == 0` — тело лежит ровно на боку) `signum` дал бы `+1` и увёл
/// бы опорную точку на верхний торец вместо середины образующей. Это
/// завышает глубину проникновения в пол и даёт неверное плечо `r` в
/// импульсной формуле удара.
pub(crate) fn sign_or_zero(x: f32) -> f32 {
    if x == 0.0 {
        0.0
    } else {
        x.signum()
    }
}

impl Primitive {
    pub fn volume(&self) -> f32 {
        match self {
            Primitive::Cuboid { half, .. } => 8.0 * half.x * half.y * half.z,
            Primitive::Cylinder { radius, height, .. } => PI * radius * radius * height,
        }
    }

    pub fn center(&self) -> Vec3 {
        match self {
            Primitive::Cuboid { center, .. } | Primitive::Cylinder { center, .. } => *center,
        }
    }

    fn translated(self, offset: Vec3) -> Self {
        match self {
            Primitive::Cuboid { center, half } => Primitive::Cuboid {
                center: center + offset,
                half,
            },
            Primitive::Cylinder {
                center,
                radius,
                height,
            } => Primitive::Cylinder {
                center: center + offset,
                radius,
                height,
            },
        }
    }

    /// Диагональ собственного тензора инерции примитива массой `mass`
    /// относительно его центра (оси — локальные X, Y, Z).
    fn inertia_diag(&self, mass: f32) -> Vec3 {
        match self {
            Primitive::Cuboid { half, .. } => {
                let d = *half * 2.0;
                Vec3::new(
                    mass / 12.0 * (d.y * d.y + d.z * d.z),
                    mass / 12.0 * (d.x * d.x + d.z * d.z),
                    mass / 12.0 * (d.x * d.x + d.y * d.y),
                )
            }
            Primitive::Cylinder { radius, height, .. } => {
                let r2 = radius * radius;
                let h2 = height * height;
                let ixz = mass * (3.0 * r2 + h2) / 12.0;
                Vec3::new(ixz, 0.5 * mass * r2, ixz)
            }
        }
    }

    /// Опорная точка примитива в направлении `dir` — аналитически.
    pub fn support(&self, dir: Vec3) -> Vec3 {
        match self {
            Primitive::Cuboid { center, half } => {
                *center
                    + Vec3::new(
                        half.x * sign_or_zero(dir.x),
                        half.y * sign_or_zero(dir.y),
                        half.z * sign_or_zero(dir.z),
                    )
            }
            Primitive::Cylinder {
                center,
                radius,
                height,
            } => {
                let radial = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero() * *radius;
                *center + radial + Vec3::Y * (height / 2.0 * sign_or_zero(dir.y))
            }
        }
    }

    /// Все опорные точки примитива в направлении `dir` — не одна вершина,
    /// а полный контактный манифолд этого примитива, если он способен
    /// коснуться пола не одной точкой:
    /// - кубоид — все 4 угла его самой глубокой грани (та, чья нормаль
    ///   ближе всего к `dir`), но только если эта грань действительно
    ///   смотрит вниз хотя бы примерно ([`FLAT_REST_MIN_COS`]) — коробка,
    ///   лежащая плашмя, реально касается пола всеми четырьмя углами
    ///   грани одновременно, но узкая боковая грань тонкого кубоида
    ///   (например, столешница на боку), развёрнутая «с ребра», не даёт
    ///   4 точки настоящего контакта — только одна аналитическая вершина;
    /// - цилиндр, стоящий на торце (`dir` почти вдоль оси,
    ///   [`FLAT_REST_MIN_COS`]) — 4 точки обода этого торца: тело
    ///   действительно лежит плоским кругом, и манифолд из одной
    ///   центральной точки не давал бы ни проверки опрокидывания, ни
    ///   клэмпа покоя (обоим нужно ≥2 точек) — вертикально стоящая
    ///   гантель мелко дрожала бы от невязки импульсов;
    /// - иначе цилиндр лежит на боку и касается пола линией по образующей
    ///   — манифолд линии — её два конца. Кататься вокруг образующей это
    ///   не мешает (оба конца на ней и лежат), но качание вдоль оси
    ///   цилиндра точки на концах удерживают; одна точка посередине
    ///   (как было раньше) не удерживала — у лежащей упаковки банок
    ///   торцевые края качались вверх-вниз, не находя опоры.
    pub fn support_points(&self, dir: Vec3) -> Vec<Vec3> {
        match self {
            Primitive::Cuboid { center, half } => {
                // Грань, чья осевая нормаль (±X/±Y/±Z) ближе всего к dir —
                // та из трёх осей, у которой |dir| по этой оси максимальна.
                let ax = [(Vec3::X, dir.x), (Vec3::Y, dir.y), (Vec3::Z, dir.z)]
                    .into_iter()
                    .max_by(|(_, a), (_, b)| a.abs().partial_cmp(&b.abs()).unwrap())
                    .unwrap();
                let (fixed_axis, sign) = (ax.0, ax.1.signum());
                if ax.1.abs() < FLAT_REST_MIN_COS {
                    // Ни одна из трёх граней-кандидатов не смотрит вниз
                    // достаточно прямо (кубоид стоит на ребре/угле) —
                    // манифолд из 4 «плоских» точек был бы неверным.
                    return vec![self.support(dir)];
                }

                let (u, v) = if fixed_axis == Vec3::X {
                    (Vec3::Y, Vec3::Z)
                } else if fixed_axis == Vec3::Y {
                    (Vec3::X, Vec3::Z)
                } else {
                    (Vec3::X, Vec3::Y)
                };
                let base = *center + fixed_axis * (sign * fixed_axis.dot(*half).abs());
                let hu = u.dot(*half).abs();
                let hv = v.dot(*half).abs();
                vec![
                    base + u * hu + v * hv,
                    base + u * hu - v * hv,
                    base - u * hu + v * hv,
                    base - u * hu - v * hv,
                ]
            }
            Primitive::Cylinder {
                center,
                radius,
                height,
            } => {
                if dir.y.abs() < FLAT_REST_MIN_COS {
                    // На боку цилиндр касается пола ЛИНИЕЙ по образующей —
                    // манифолд этой линии — её два конца, а не одна точка
                    // посередине. С одной серединной точкой качание тела
                    // вдоль оси цилиндра ничем не удерживалось: у лежащей
                    // упаковки банок торцевые края ходили вверх-вниз,
                    // «не касаясь пола», потому что точек контакта на
                    // концах образующих в манифолде просто не было. Вдвойне
                    // плохо, что серединная точка ещё и скачет: стоит телу
                    // чуть качнуться (у dir появляется y-компонента), как
                    // support() перебрасывает опору на край торца — разрыв
                    // опорной точки раскачивал тело вместо гашения.
                    let radial = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero() * *radius;
                    let hy = Vec3::Y * (height / 2.0);
                    return vec![*center + radial - hy, *center + radial + hy];
                }
                // Стоит на торце: манифолд — 4 точки обода этого торца.
                let cap = *center + Vec3::Y * (height / 2.0 * dir.y.signum());
                vec![
                    cap + Vec3::X * *radius,
                    cap - Vec3::X * *radius,
                    cap + Vec3::Z * *radius,
                    cap - Vec3::Z * *radius,
                ]
            }
        }
    }

    /// Грани примитива. У цилиндра первые две грани — торцы (верхний,
    /// нижний — вписанные квадраты), затем сегменты бока.
    fn faces(&self, name: &'static str) -> Vec<Face> {
        match self {
            Primitive::Cuboid { center, half } => {
                let c = *center;
                let h = *half;
                vec![
                    quad(name, c + Vec3::X * h.x, Vec3::X, Vec3::Z, Vec3::NEG_Y, h.z, h.y),
                    quad(name, c - Vec3::X * h.x, Vec3::NEG_X, Vec3::Z, Vec3::Y, h.z, h.y),
                    quad(name, c + Vec3::Y * h.y, Vec3::Y, Vec3::X, Vec3::NEG_Z, h.x, h.z),
                    quad(name, c - Vec3::Y * h.y, Vec3::NEG_Y, Vec3::X, Vec3::Z, h.x, h.z),
                    quad(name, c + Vec3::Z * h.z, Vec3::Z, Vec3::X, Vec3::Y, h.x, h.y),
                    quad(name, c - Vec3::Z * h.z, Vec3::NEG_Z, Vec3::X, Vec3::NEG_Y, h.x, h.y),
                ]
            }
            Primitive::Cylinder {
                center,
                radius,
                height,
            } => {
                let hy = height / 2.0;
                let mut faces = Vec::with_capacity(SEGMENTS + 2);
                // Торцы: вписанные квадраты (полусторона r/√2).
                let s = radius / 2.0_f32.sqrt();
                faces.push(quad(name, *center + Vec3::Y * hy, Vec3::Y, Vec3::X, Vec3::NEG_Z, s, s));
                faces.push(quad(name, *center - Vec3::Y * hy, Vec3::NEG_Y, Vec3::X, Vec3::Z, s, s));
                // Боковые сегменты — многогранная аппроксимация круглой
                // боковой поверхности, не настоящие плоские грани (см.
                // Face::curved_approximation).
                for i in 0..SEGMENTS {
                    let a0 = i as f32 / SEGMENTS as f32 * TAU;
                    let a1 = (i + 1) as f32 / SEGMENTS as f32 * TAU;
                    let am = (a0 + a1) / 2.0;
                    let p =
                        |a: f32, y: f32| *center + Vec3::new(radius * a.cos(), y, radius * a.sin());
                    faces.push(Face {
                        name,
                        vertices: [p(a1, -hy), p(a0, -hy), p(a0, hy), p(a1, hy)],
                        normal: Vec3::new(am.cos(), 0.0, am.sin()),
                        curved_approximation: true,
                    });
                }
                faces
            }
        }
    }
}

/// Грань-квад по центру, нормали и ортам сторон (требование: t × b = n).
/// Всегда настоящая плоская грань (кубоид или торец цилиндра) — см.
/// [`Face::curved_approximation`].
fn quad(name: &'static str, center: Vec3, normal: Vec3, t: Vec3, b: Vec3, ht: f32, hb: f32) -> Face {
    Face {
        name,
        vertices: [
            center - t * ht - b * hb,
            center + t * ht - b * hb,
            center + t * ht + b * hb,
            center - t * ht + b * hb,
        ],
        normal,
        curved_approximation: false,
    }
}

/// Составное тело: примитивы с массами, суммарный список граней
/// и физические характеристики по формулам из шапки модуля.
pub struct CompositeBody {
    primitives: Vec<(Primitive, f32)>,
    faces: Vec<Face>,
    /// Диапазон граней каждого примитива в `faces` (в порядке добавления).
    face_ranges: Vec<Range<usize>>,
    mass: f32,
}

impl CompositeBody {
    /// Собирает тело из именованных примитивов. Масса `mass` распределяется
    /// пропорционально объёмам; все примитивы сдвигаются так, чтобы общий
    /// центр масс оказался в начале локальных координат.
    pub fn new(mass: f32, parts: Vec<(Primitive, &'static str)>) -> Self {
        let volumes: Vec<f32> = parts.iter().map(|(p, _)| p.volume()).collect();
        let total_volume: f32 = volumes.iter().sum::<f32>().max(1e-9);
        let masses: Vec<f32> = volumes.iter().map(|v| mass * v / total_volume).collect();

        // Общий центр масс — и перенос его в начало координат.
        let com = parts
            .iter()
            .zip(&masses)
            .map(|((p, _), m)| p.center() * *m)
            .sum::<Vec3>()
            / mass.max(1e-9);

        let mut primitives = Vec::with_capacity(parts.len());
        let mut faces = Vec::new();
        let mut face_ranges = Vec::with_capacity(parts.len());
        for ((p, name), m) in parts.into_iter().zip(masses) {
            let p = p.translated(-com);
            let start = faces.len();
            faces.extend(p.faces(name));
            face_ranges.push(start..faces.len());
            primitives.push((p, m));
        }

        Self {
            primitives,
            faces,
            face_ranges,
            mass,
        }
    }

    pub fn mass(&self) -> f32 {
        self.mass
    }

    pub fn faces(&self) -> &[Face] {
        &self.faces
    }

    pub fn primitives(&self) -> &[(Primitive, f32)] {
        &self.primitives
    }

    /// Диапазон индексов граней `index`-го примитива в [`Self::faces`].
    pub fn face_range(&self, index: usize) -> Range<usize> {
        self.face_ranges[index].clone()
    }

    /// Момент инерции вокруг оси `axis` через центр масс: собственные
    /// моменты примитивов плюс перенос по теореме Штейнера.
    pub fn moment_of_inertia(&self, axis: Vec3) -> f32 {
        let n = axis.normalize_or_zero();
        let mut total = 0.0;
        for (p, m) in &self.primitives {
            let diag = p.inertia_diag(*m);
            let own = diag.x * n.x * n.x + diag.y * n.y * n.y + diag.z * n.z * n.z;
            let c = p.center();
            let steiner = m * (c.length_squared() - c.dot(n).powi(2));
            total += own + steiner;
        }
        total.max(1e-6)
    }

    /// Опорная точка составного тела: максимум опорных точек примитивов.
    pub fn support(&self, dir: Vec3) -> Vec3 {
        let mut best = Vec3::ZERO;
        let mut best_d = f32::MIN;
        for (p, _) in &self.primitives {
            let s = p.support(dir);
            let d = s.dot(dir);
            if d > best_d {
                best_d = d;
                best = s;
            }
        }
        best
    }

    /// Все точки контакта составного тела в направлении `dir`: точки
    /// опоры (см. [`Primitive::support_points`]) каждого примитива,
    /// отфильтрованные до тех, что реально близки к самой глубокой (в
    /// пределах [`COMPOSITE_CONTACT_DEPTH_EPSILON`]).
    ///
    /// Нужен, чтобы разрешать столкновение по нескольким одновременным
    /// опорам, а не по одной экстраполированной грани: у стола — 4 ножки,
    /// у лампы — основание и плафон (разного сечения), лёжа на боку они
    /// касаются пола в разных точках одновременно, и выравнивание тела
    /// только по одной из них (как это раньше делала resting_face) либо
    /// проваливает остальные опоры под пол, либо оставляет их висеть в
    /// воздухе.
    ///
    /// Фильтрация по глубине обязательна: без нее, например, у стоящего
    /// на ножках стола манифолд включал бы ещё и все точки столешницы
    /// (которая на 0.6 выше и пола не касается вовсе), и на каждом кадре
    /// падения состав манифолда (сколько в нём точек и от каких
    /// примитивов) менялся бы почти произвольно — импульсное разрешение
    /// на таком «дребезжащем» манифолде даёт то резкое выталкивание, то
    /// неверно распределённый импульс, из-за чего тело либо подпрыгивало
    /// (ножки то утопали в пол, то их выталкивало обратно), либо
    /// переворачивалось от случайно накопленной угловой скорости.
    pub fn support_points(&self, dir: Vec3) -> Vec<Vec3> {
        let candidates = self.support_points_unfiltered(dir);
        let deepest = candidates
            .iter()
            .copied()
            .map(|v| v.dot(dir))
            .fold(f32::MIN, f32::max);
        candidates
            .into_iter()
            .filter(|v| deepest - v.dot(dir) <= COMPOSITE_CONTACT_DEPTH_EPSILON)
            .collect()
    }

    /// Эталонный манифолд составного тела: опорные точки ВСЕХ примитивов
    /// в направлении `dir`, без отбора по глубине, который делает
    /// [`Self::support_points`].
    ///
    /// Единый источник опорных точек для разрешения контакта (см.
    /// [`crate::tovar::Tovar::support_points_unfiltered`]): выравнивание
    /// позы выбирает из него опорную подгруппу проекцией на нормаль
    /// опорной грани (у стоящей лампы останутся 4 угла основания, стойка
    /// и плафон отсеются как лежащие выше вдоль этой нормали), а
    /// импульсное разрешение — по фактической высоте над полом (у лампы
    /// на боку это даст опору и на основание, и на плафон сразу).
    /// Отбор по глубине здесь недопустим: глубина меряется вдоль текущего
    /// наклона, и состав набора «дребезжал» бы от кадра к кадру.
    pub fn support_points_unfiltered(&self, dir: Vec3) -> Vec<Vec3> {
        self.primitives
            .iter()
            .flat_map(|(p, _)| p.support_points(dir))
            .collect()
    }

    /// Наборы (меш, материал, трансформ) для визуализации примитивов тела.
    pub fn visual_parts(
        &self,
        meshes: &mut Assets<Mesh>,
        material: &Handle<StandardMaterial>,
    ) -> Vec<(Mesh3d, MeshMaterial3d<StandardMaterial>, Transform)> {
        self.primitives
            .iter()
            .map(|(p, _)| {
                let (mesh, transform) = match p {
                    Primitive::Cuboid { center, half } => (
                        meshes.add(Cuboid::new(half.x * 2.0, half.y * 2.0, half.z * 2.0)),
                        Transform::from_translation(*center),
                    ),
                    Primitive::Cylinder {
                        center,
                        radius,
                        height,
                    } => (
                        meshes.add(Cylinder::new(*radius, *height)),
                        Transform::from_translation(*center),
                    ),
                };
                (Mesh3d(mesh), MeshMaterial3d(material.clone()), transform)
            })
            .collect()
    }
}

/// Случайное положение наклейки на торце цилиндра (плоский круг):
/// центр наклейки не дальше от оси, чем позволяет её полудиагональ, —
/// наклейка целиком внутри круга. `cap_center` — центр торца.
pub(crate) fn cap_barcode_placement(cap_center: Vec3, radius: f32) -> (Vec3, Vec2) {
    let size = Vec2::new(radius * 0.7, radius * 0.4);
    let max_offset = (radius * 0.95 - size.length() / 2.0).max(0.0);
    let d = rng::range_f32(0.0, max_offset);
    let phi = rng::range_f32(0.0, TAU);
    (
        cap_center + Vec3::new(d * phi.cos(), 0.0, d * phi.sin()),
        size,
    )
}

/// Штрих-код на боку цилиндра-примитива составного тела (`primitive_index`
/// в [`CompositeBody::primitives`]): дуга наклейки ограничена
/// [`MAX_BARCODE_ARC`] — сильнее изогнутый код не считывается, — а по
/// высоте наклейка целиком на боковой поверхности с отступами. `angle` —
/// угол на окружности (радианы, отсчёт как у сегментов граней);
/// вызывающий код выбирает его сам, потому что у формы могут быть
/// «запретные» дуги (например, ручки кастрюли).
pub(crate) fn cylinder_side_barcode(
    shape: &CompositeBody,
    primitive_index: usize,
    angle: f32,
) -> Barcode {
    let (primitive, _) = &shape.primitives()[primitive_index];
    let Primitive::Cylinder {
        center,
        radius,
        height,
    } = primitive
    else {
        panic!("cylinder_side_barcode: примитив {primitive_index} не цилиндр");
    };
    let sticker_h = height * 0.5;
    let y_half = (height / 2.0 - sticker_h / 2.0 - 0.05 * height).max(0.0);
    let y = rng::range_f32(-y_half, y_half);
    let angle = angle.rem_euclid(TAU);
    let segment = ((angle / TAU * SEGMENTS as f32) as usize).min(SEGMENTS - 1);
    Barcode {
        face_index: shape.face_range(primitive_index).start + 2 + segment,
        local_position: *center + Vec3::new(radius * angle.cos(), y, radius * angle.sin()),
        size: Vec2::new(radius * MAX_BARCODE_ARC, sticker_h),
        normal: Vec3::new(angle.cos(), 0.0, angle.sin()),
        damage: 0.0,
        code: random_barcode_value(),
    }
}

/// Наклейка штрих-кода как визуальный бандл: меш, материал, трансформ и
/// маркеры теней. Наклейка — тонкая накладка поверх поверхности объекта
/// (со сдвигом по нормали против z-fighting), поэтому она не должна ни
/// отбрасывать тень на саму поверхность (`NotShadowCaster`, иначе на месте
/// кода появляется паразитная тёмная полоса), ни принимать чужую
/// (`NotShadowReceiver`, иначе тень от объекта ложится на код и «съедает»
/// его контраст).
pub(crate) type StickerPart = (
    Mesh3d,
    MeshMaterial3d<StandardMaterial>,
    Transform,
    NotShadowCaster,
    NotShadowReceiver,
);

/// Направление первой стороны наклейки для составного тела.
///
/// У наклейки на изогнутом боку (кастрюля, тубус) тангенс берётся по
/// окружности — `Y × нормаль`, а не по хорде грани-сегмента: по хорде
/// наклейка вышла бы скошенной на половину угла сегмента. На плоской грани
/// (торец, стенка) тангенс — направление первого ребра грани, ровно то же,
/// по которому считалось размещение.
pub(crate) fn sticker_tangent(shape: &CompositeBody, barcode: &Barcode) -> Vec3 {
    let face = &shape.faces()[barcode.face_index];
    if face.curved_approximation {
        Vec3::Y.cross(barcode.normal).normalize()
    } else {
        (face.vertices[1] - face.vertices[0]).normalize()
    }
}

/// Порождает дочерними сущностями `root` полное визуальное представление
/// составного тела: корпус из примитивов в материале `material` и наклейку
/// штрих-кода.
///
/// Общая реализация [`crate::tovar::Tovar::spawn_visual`] для всех составных товаров —
/// они отличаются только материалом корпуса, а геометрия и наклейка у всех
/// строятся одинаково.
pub(crate) fn spawn_composite_visual(
    shape: &CompositeBody,
    barcode: &Barcode,
    material: StandardMaterial,
    root: Entity,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let material = materials.add(material);
    let parts = shape.visual_parts(meshes, &material);
    let tangent = sticker_tangent(shape, barcode);
    let sticker_parts = barcode_sticker_parts(meshes, materials, barcode, tangent);

    commands.entity(root).with_children(|parent| {
        for part in parts {
            parent.spawn(part);
        }
        for part in sticker_parts {
            parent.spawn(part);
        }
    });
}

/// Детали визуализации штрих-кода: белая подложка и чёрные полосы.
/// `tangent` — направление первой стороны наклейки (перпендикуляр к её
/// нормали); для плоских граней передавайте направление первого ребра
/// грани — тогда визуализация совпадает с расчётом размещения.
pub(crate) fn barcode_sticker_parts(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    barcode: &Barcode,
    tangent: Vec3,
) -> Vec<StickerPart> {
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

    let normal = barcode.normal;
    let bitangent = normal.cross(tangent);
    let rotation = Quat::from_mat3(&Mat3::from_cols(tangent, bitangent, normal));
    let position = barcode.local_position + normal * 0.002;

    let mut parts = vec![(
        Mesh3d(meshes.add(RectPrimitive::new(barcode.size.x, barcode.size.y))),
        MeshMaterial3d(label_material),
        Transform::from_translation(position).with_rotation(rotation),
        NotShadowCaster,
        NotShadowReceiver,
    )];

    let widths = barcode.bar_widths();
    let stripes = widths.len();
    let stripe_w = barcode.size.x * 0.6 / stripes as f32;
    for (i, frac) in widths.into_iter().enumerate() {
        let t = (i as f32 + 0.5) / stripes as f32 - 0.5;
        let w = stripe_w * frac;
        parts.push((
            Mesh3d(meshes.add(RectPrimitive::new(w, barcode.size.y * 0.75))),
            MeshMaterial3d(stripe_material.clone()),
            Transform::from_translation(
                position + rotation * Vec3::new(t * barcode.size.x * 0.85, 0.0, 0.002),
            )
            .with_rotation(rotation),
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }

    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_unit_cubes() -> CompositeBody {
        CompositeBody::new(
            2.0,
            vec![
                (
                    Primitive::Cuboid {
                        center: Vec3::new(-1.0, 0.0, 0.0),
                        half: Vec3::splat(0.5),
                    },
                    "a",
                ),
                (
                    Primitive::Cuboid {
                        center: Vec3::new(1.0, 0.0, 0.0),
                        half: Vec3::splat(0.5),
                    },
                    "b",
                ),
            ],
        )
    }

    #[test]
    fn mass_distributed_by_volume_and_com_recentered() {
        let shape = CompositeBody::new(
            3.0,
            vec![
                (
                    Primitive::Cuboid {
                        center: Vec3::new(-1.0, 0.0, 0.0),
                        half: Vec3::splat(0.5),
                    },
                    "a",
                ),
                (
                    Primitive::Cuboid {
                        center: Vec3::new(3.0, 0.5, 0.0),
                        half: Vec3::splat(0.5),
                    },
                    "b",
                ),
            ],
        );
        // Объёмы равны — массы поровну.
        assert!((shape.primitives()[0].1 - 1.5).abs() < 1e-5);
        assert!((shape.primitives()[1].1 - 1.5).abs() < 1e-5);
        // Центр масс перенесён в начало координат.
        let com = shape
            .primitives()
            .iter()
            .map(|(p, m)| p.center() * *m)
            .sum::<Vec3>()
            / shape.mass();
        assert!(com.length() < 1e-4, "{com:?}");
    }

    #[test]
    fn steiner_term_increases_inertia_for_offset_parts() {
        let shape = two_unit_cubes();
        // Кубы лежат на оси X: вокруг X — только собственные моменты
        // (перенос нулевой), вокруг Y добавляется Σ m·d² по Штейнеру.
        let ix = shape.moment_of_inertia(Vec3::X);
        let iy = shape.moment_of_inertia(Vec3::Y);
        // Собственный момент куба 1 кг со стороной 1: 1/12·(1+1) = 1/6.
        assert!((ix - 2.0 / 6.0).abs() < 1e-4, "{ix}");
        assert!((iy - (2.0 / 6.0 + 2.0 * 1.0)).abs() < 1e-4, "{iy}");
    }

    #[test]
    fn support_accounts_for_cylinder_curvature() {
        let shape = CompositeBody::new(
            1.0,
            vec![(
                Primitive::Cylinder {
                    center: Vec3::ZERO,
                    radius: 0.5,
                    height: 1.0,
                },
                "c",
            )],
        );
        // По диагонали в плоскости XZ опора лежит ровно на окружности —
        // сегментная аппроксимация граней дала бы меньший радиус.
        let s = shape.support(Vec3::new(1.0, 0.0, 1.0).normalize());
        assert!((Vec2::new(s.x, s.z).length() - 0.5).abs() < 1e-5);
        assert!((shape.support(Vec3::Y).y - 0.5).abs() < 1e-5);
    }

    /// Регрессия: при строго горизонтальном `dir` (`dir.y == 0` — тело
    /// лежит ровно на боку) опорная точка цилиндра-примитива бралась через
    /// `f32::signum`, который на нуле даёт `+1.0`, и уезжала на верхний
    /// торец вместо середины образующей. У тубуса и гантели именно этим
    /// местом считается контакт с полом при укладке на бок.
    #[test]
    fn support_on_exactly_horizontal_dir_stays_on_generatrix() {
        let cyl = Primitive::Cylinder {
            center: Vec3::ZERO,
            radius: 0.5,
            height: 2.0,
        };
        for dir in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
            let s = cyl.support(dir);
            assert!(s.y.abs() < 1e-6, "опора при {dir:?} уехала на торец: {s:?}");
            assert!((Vec2::new(s.x, s.z).length() - 0.5).abs() < 1e-5, "{s:?}");
        }
        // Осмысленный знак по-прежнему учитывается.
        assert!((cyl.support(Vec3::Y).y - 1.0).abs() < 1e-6);
        assert!((cyl.support(Vec3::NEG_Y).y + 1.0).abs() < 1e-6);

        // У кубоида нулевая компонента направления больше не смещает
        // опору в произвольный угол — она остаётся в центре грани.
        let cub = Primitive::Cuboid {
            center: Vec3::ZERO,
            half: Vec3::splat(0.5),
        };
        let s = cub.support(Vec3::X);
        assert!((s - Vec3::new(0.5, 0.0, 0.0)).length() < 1e-6, "{s:?}");
    }

    #[test]
    fn faces_have_unit_normals_and_ranges_cover_all() {
        let shape = two_unit_cubes();
        for face in shape.faces() {
            assert!((face.normal.length() - 1.0).abs() < 1e-5);
            // Ориентация: (v1−v0)×(v3−v0) сонаправлено нормали.
            let n = (face.vertices[1] - face.vertices[0])
                .cross(face.vertices[3] - face.vertices[0]);
            assert!(n.normalize().dot(face.normal) > 0.99);
        }
        assert_eq!(shape.face_range(0).start, 0);
        assert_eq!(shape.face_range(1).end, shape.faces().len());
    }
}
