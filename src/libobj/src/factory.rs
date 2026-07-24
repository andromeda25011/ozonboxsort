//! Абстрактная фабрика товаров.
//!
//! [`TovarKind`] перечисляет виды создаваемых объектов, [`TovarFactory`] —
//! интерфейс фабрики, [`ParallelogramFactory`] — конкретная фабрика,
//! создающая коробки и конверты на основе [`ParallelogramTovar`],
//! [`CylinderFactory`] — фабрика цилиндрических товаров ([`CylinderTovar`]).
//!
//! Помимо абстрактной фабрики есть параметризованный фабричный метод
//! [`create_tovar`]: принимает элемент перечисления [`TovarShape`]
//! (все формы библиотеки, включая составные) и возвращает готовый
//! объект как трейт-объект `Box<dyn Tovar>`.

use bevy::ecs::component::Mutable;
use bevy::prelude::*;

use crate::bundle::BundleTovar;
use crate::canister::CanisterTovar;
use crate::canpack::CanPackTovar;
use crate::cylinder::CylinderTovar;
use crate::dumbbell::DumbbellTovar;
use crate::lamp::LampTovar;
use crate::parallelogram::ParallelogramTovar;
use crate::pot::PotTovar;
use crate::table::TableTovar;
use crate::tovar::Tovar;
use crate::tubus::TubusTovar;

/// Вид создаваемого объекта.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TovarKind {
    /// Коробка — полноценный параллелограмм заданной высоты.
    Korobka,
    /// Конверт — тот же параллелограмм, но его высота стремится к нулю.
    Konvert,
}

/// Высота конверта: стремится к нулю, но не равна ему — точный ноль дал бы
/// вырожденный меш и нулевой момент инерции.
pub const KONVERT_HEIGHT: f32 = 1e-3;

/// Доля массы коробки, приходящаяся на конверт.
pub const KONVERT_MASS_RATIO: f32 = 0.05;

/// Абстрактная фабрика: создаёт объект-товар по виду [`TovarKind`].
///
/// Возвращаемый тип — ассоциированный, поэтому фабрика отдаёт готовый
/// объект, реализующий [`Tovar`] и пригодный для вставки в мир Bevy
/// как компонент. Код, работающий с фабрикой, пишется generic по
/// `F: TovarFactory` и не зависит от конкретного типа товара.
pub trait TovarFactory {
    /// Тип создаваемого объекта.
    type Object: Tovar + Component<Mutability = Mutable>;

    /// Создаёт и возвращает объект заданного вида.
    fn create(&self, kind: TovarKind) -> Self::Object;
}

/// Конкретная фабрика параллелограммных товаров.
///
/// Хранит базовые параметры: стороны основания-параллелограмма
/// (`edge_a`, `edge_b` в плоскости XY), высоту коробки `height`
/// (экструзия по Z) и её массу `mass`.
#[derive(Debug, Clone)]
pub struct ParallelogramFactory {
    pub edge_a: Vec2,
    pub edge_b: Vec2,
    pub height: f32,
    pub mass: f32,
}

impl Default for ParallelogramFactory {
    fn default() -> Self {
        Self {
            edge_a: Vec2::new(1.4, 0.0),
            edge_b: Vec2::new(0.5, 0.9),
            height: 0.6,
            mass: 2.0,
        }
    }
}

impl TovarFactory for ParallelogramFactory {
    type Object = ParallelogramTovar;

    fn create(&self, kind: TovarKind) -> ParallelogramTovar {
        match kind {
            TovarKind::Korobka => {
                ParallelogramTovar::new(self.edge_a, self.edge_b, self.height, self.mass)
            }
            TovarKind::Konvert => ParallelogramTovar::new(
                self.edge_a,
                self.edge_b,
                KONVERT_HEIGHT,
                self.mass * KONVERT_MASS_RATIO,
            ),
        }
    }
}

/// Конкретная фабрика цилиндрических товаров.
///
/// Хранит радиус `radius`, высоту `height` (ось цилиндра — Y) и массу
/// `mass`. [`TovarKind::Korobka`] — полноценный цилиндр (банка, туба),
/// [`TovarKind::Konvert`] — тот же цилиндр с высотой, стремящейся к нулю
/// (плоский диск); штрих-код у него ложится на торец-плоскость.
#[derive(Debug, Clone)]
pub struct CylinderFactory {
    pub radius: f32,
    pub height: f32,
    pub mass: f32,
}

impl Default for CylinderFactory {
    fn default() -> Self {
        Self {
            radius: 0.45,
            height: 0.9,
            mass: 1.5,
        }
    }
}

impl TovarFactory for CylinderFactory {
    type Object = CylinderTovar;

    fn create(&self, kind: TovarKind) -> CylinderTovar {
        match kind {
            TovarKind::Korobka => CylinderTovar::new(self.radius, self.height, self.mass),
            TovarKind::Konvert => CylinderTovar::new(
                self.radius,
                KONVERT_HEIGHT,
                self.mass * KONVERT_MASS_RATIO,
            ),
        }
    }
}

/// Форма товара для параметризованного фабричного метода [`create_tovar`]:
/// перечисляет все виды объектов библиотеки, включая составные.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TovarShape {
    /// Коробка — параллелограммный товар ([`ParallelogramTovar`]).
    Korobka,
    /// Конверт — коробка с высотой, стремящейся к нулю.
    Konvert,
    /// Цилиндр ([`CylinderTovar`]): банка, туба.
    Cylinder,
    /// Лампа ([`LampTovar`]): основание, стойка, плафон.
    Lamp,
    /// Стол ([`TableTovar`]): столешница и четыре ножки.
    Table,
    /// Гантель ([`DumbbellTovar`]): гриф и два диска.
    Dumbbell,
    /// Кастрюля ([`PotTovar`]): корпус-цилиндр и две ручки.
    Pot,
    /// Тубус ([`TubusTovar`]): корпус и две заглушки на торцах.
    Tubus,
    /// Упаковка банок ([`CanPackTovar`]): блок 2×3 банок в термоплёнке.
    CanPack,
    /// Сборная посылка ([`BundleTovar`]): две стянутые вместе коробки.
    Bundle,
    /// Канистра ([`CanisterTovar`]): корпус и горлышко с крышкой.
    Canister,
}

/// Массы составных товаров по умолчанию, кг.
const LAMP_MASS: f32 = 3.0;
const TABLE_MASS: f32 = 8.0;
const DUMBBELL_MASS: f32 = 5.0;
const POT_MASS: f32 = 2.5;
const TUBUS_MASS: f32 = 0.8;
const CAN_PACK_MASS: f32 = 3.0;
const BUNDLE_MASS: f32 = 4.0;
const CANISTER_MASS: f32 = 3.5;

/// Параметризованный фабричный метод: первым аргументом принимает вид
/// объекта — элемент перечисления [`TovarShape`], остальными — параметры
/// создания (`params`), и возвращает готовый объект-товар.
///
/// Возвращается трейт-объект `Box<dyn Tovar>` — вызывающий код работает
/// с объектом только через интерфейс [`Tovar`] и не зависит от
/// конкретного типа.
///
/// `params` — размеры и масса в порядке аргументов конструктора формы;
/// хвост можно опустить (`&[]` — целиком типовые размеры), недостающие
/// значения берутся по умолчанию. Лишние параметры — ошибка (паника).
/// Порядок по формам:
///
/// - [`TovarShape::Korobka`] / [`TovarShape::Konvert`]:
///   `[edge_a.x, edge_a.y, edge_b.x, edge_b.y, height, mass]`; у конверта
///   высота всё равно [`KONVERT_HEIGHT`], а масса — доля
///   [`KONVERT_MASS_RATIO`] от переданной;
/// - [`TovarShape::Cylinder`]: `[radius, height, mass]`;
/// - [`TovarShape::Lamp`]: `[base_half.x, base_half.y, base_half.z,
///   stem_radius, stem_height, shade_half.x, shade_half.y, shade_half.z,
///   mass]`;
/// - [`TovarShape::Table`]: `[top_half.x, top_half.y, top_half.z,
///   leg_radius, leg_height, mass]`;
/// - [`TovarShape::Dumbbell`]: `[bar_radius, bar_length, disc_radius,
///   disc_thickness, mass]`;
/// - [`TovarShape::Pot`]: `[body_radius, body_height, handle_half.x,
///   handle_half.y, handle_half.z, mass]`;
/// - [`TovarShape::Tubus`]: `[body_radius, body_length, cap_radius,
///   cap_thickness, mass]`;
/// - [`TovarShape::CanPack`]: `[can_radius, can_height, mass]`;
/// - [`TovarShape::Bundle`]: `[big_half.x, big_half.y, big_half.z,
///   small_half.x, small_half.y, small_half.z, offset.x, offset.z, mass]`;
/// - [`TovarShape::Canister`]: `[body_half.x, body_half.y, body_half.z,
///   neck_radius, neck_height, mass]`.
pub fn create_tovar(shape: TovarShape, params: &[f32]) -> Box<dyn Tovar> {
    let expected = match shape {
        TovarShape::Korobka | TovarShape::Konvert => 6,
        TovarShape::Cylinder => 3,
        TovarShape::Lamp => 9,
        TovarShape::Table => 6,
        TovarShape::Dumbbell => 5,
        TovarShape::Pot => 6,
        TovarShape::Tubus => 5,
        TovarShape::CanPack => 3,
        TovarShape::Bundle => 9,
        TovarShape::Canister => 6,
    };
    assert!(
        params.len() <= expected,
        "{shape:?}: передано {} параметров, форма принимает не более {expected}",
        params.len()
    );
    // i-й параметр или значение по умолчанию, если хвост опущен.
    let p = |i: usize, default: f32| params.get(i).copied().unwrap_or(default);

    match shape {
        TovarShape::Korobka | TovarShape::Konvert => {
            let d = ParallelogramFactory::default();
            let factory = ParallelogramFactory {
                edge_a: Vec2::new(p(0, d.edge_a.x), p(1, d.edge_a.y)),
                edge_b: Vec2::new(p(2, d.edge_b.x), p(3, d.edge_b.y)),
                height: p(4, d.height),
                mass: p(5, d.mass),
            };
            let kind = if shape == TovarShape::Korobka {
                TovarKind::Korobka
            } else {
                TovarKind::Konvert
            };
            Box::new(factory.create(kind))
        }
        TovarShape::Cylinder => {
            let d = CylinderFactory::default();
            let factory = CylinderFactory {
                radius: p(0, d.radius),
                height: p(1, d.height),
                mass: p(2, d.mass),
            };
            Box::new(factory.create(TovarKind::Korobka))
        }
        // Размеры по умолчанию у составных форм — как в их `standard`.
        TovarShape::Lamp => Box::new(LampTovar::new(
            Vec3::new(p(0, 0.45), p(1, 0.06), p(2, 0.35)),
            p(3, 0.05),
            p(4, 0.7),
            Vec3::new(p(5, 0.3), p(6, 0.18), p(7, 0.22)),
            p(8, LAMP_MASS),
        )),
        TovarShape::Table => Box::new(TableTovar::new(
            Vec3::new(p(0, 0.7), p(1, 0.05), p(2, 0.5)),
            p(3, 0.06),
            p(4, 0.6),
            p(5, TABLE_MASS),
        )),
        TovarShape::Dumbbell => Box::new(DumbbellTovar::new(
            p(0, 0.05),
            p(1, 0.7),
            p(2, 0.28),
            p(3, 0.12),
            p(4, DUMBBELL_MASS),
        )),
        TovarShape::Pot => Box::new(PotTovar::new(
            p(0, 0.35),
            p(1, 0.4),
            Vec3::new(p(2, 0.08), p(3, 0.03), p(4, 0.12)),
            p(5, POT_MASS),
        )),
        TovarShape::Tubus => Box::new(TubusTovar::new(
            p(0, 0.12),
            p(1, 0.9),
            p(2, 0.16),
            p(3, 0.06),
            p(4, TUBUS_MASS),
        )),
        TovarShape::CanPack => Box::new(CanPackTovar::new(
            p(0, 0.12),
            p(1, 0.32),
            p(2, CAN_PACK_MASS),
        )),
        TovarShape::Bundle => Box::new(BundleTovar::new(
            Vec3::new(p(0, 0.5), p(1, 0.22), p(2, 0.35)),
            Vec3::new(p(3, 0.28), p(4, 0.16), p(5, 0.22)),
            Vec2::new(p(6, 0.15), p(7, 0.0)),
            p(8, BUNDLE_MASS),
        )),
        TovarShape::Canister => Box::new(CanisterTovar::new(
            Vec3::new(p(0, 0.32), p(1, 0.4), p(2, 0.2)),
            p(3, 0.07),
            p(4, 0.12),
            p(5, CANISTER_MASS),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Габарит созданного объекта по оси Z (высота), вычисленный по граням.
    fn height_of(tovar: &ParallelogramTovar) -> f32 {
        let mut min = f32::MAX;
        let mut max = f32::MIN;
        for face in tovar.faces() {
            for v in face.vertices {
                min = min.min(v.z);
                max = max.max(v.z);
            }
        }
        max - min
    }

    #[test]
    fn korobka_has_full_height() {
        let factory = ParallelogramFactory::default();
        let korobka = factory.create(TovarKind::Korobka);
        assert!((height_of(&korobka) - factory.height).abs() < 1e-5);
        assert_eq!(korobka.faces().len(), 6);
    }

    #[test]
    fn konvert_height_tends_to_zero() {
        let factory = ParallelogramFactory::default();
        let konvert = factory.create(TovarKind::Konvert);
        let h = height_of(&konvert);
        assert!(h > 0.0 && h <= KONVERT_HEIGHT + 1e-6, "высота {h}");
        // Основание при этом то же, что у коробки.
        assert_eq!(konvert.faces().len(), 6);
    }

    #[test]
    fn konvert_is_lighter_than_korobka() {
        let factory = ParallelogramFactory::default();
        let korobka = factory.create(TovarKind::Korobka);
        let konvert = factory.create(TovarKind::Konvert);
        assert!(konvert.mass() < korobka.mass());
    }

    /// Фабрика используется через абстрактный интерфейс.
    #[test]
    fn factory_works_through_trait() {
        fn make<F: TovarFactory>(factory: &F, kind: TovarKind) -> F::Object {
            factory.create(kind)
        }
        let factory = ParallelogramFactory::default();
        let obj = make(&factory, TovarKind::Konvert);
        assert!(obj.barcode().face_index < obj.faces().len());
        assert_eq!(obj.barcode().damage, 0.0);
    }

    /// У конверта пригодны только большие грани — узкие боковины (высота
    /// стремится к нулю) не вмещают считываемый штрих-код.
    #[test]
    fn konvert_barcode_lies_on_large_face() {
        let factory = ParallelogramFactory::default();
        for _ in 0..50 {
            let konvert = factory.create(TovarKind::Konvert);
            let name = konvert.faces()[konvert.barcode().face_index].name;
            assert!(name == "front" || name == "back", "{name}");
        }
    }

    /// Параметризованный фабричный метод создаёт каждую форму из
    /// перечисления, объект пригоден к использованию через интерфейс.
    #[test]
    fn create_tovar_builds_every_shape() {
        let shapes = [
            TovarShape::Korobka,
            TovarShape::Konvert,
            TovarShape::Cylinder,
            TovarShape::Lamp,
            TovarShape::Table,
            TovarShape::Dumbbell,
            TovarShape::Pot,
            TovarShape::Tubus,
            TovarShape::CanPack,
            TovarShape::Bundle,
            TovarShape::Canister,
        ];
        for shape in shapes {
            let tovar = create_tovar(shape, &[]);
            assert!(tovar.mass() > 0.0, "{shape:?}");
            assert!(!tovar.faces().is_empty(), "{shape:?}");
            assert!(
                tovar.barcode().face_index < tovar.faces().len(),
                "{shape:?}"
            );
            assert_eq!(tovar.barcode().damage, 0.0, "{shape:?}");
        }
    }

    /// Возвращённый трейт-объект работает через методы [`Tovar`].
    #[test]
    fn create_tovar_object_is_usable_through_trait() {
        let mut tovar = create_tovar(TovarShape::Dumbbell, &[]);
        let mass = tovar.mass();
        tovar.noise(Vec3::X, 2.0);
        let dv = tovar.body().linear_velocity.x;
        assert!((dv - 2.0 / mass).abs() < 1e-5);
    }

    /// Переданные параметры переопределяют размеры и массу по умолчанию.
    #[test]
    fn create_tovar_applies_params() {
        // Полный набор: радиус, высота, масса.
        let tovar = create_tovar(TovarShape::Cylinder, &[0.2, 1.4, 7.0]);
        assert!((tovar.mass() - 7.0).abs() < 1e-6);
        assert!((tovar.support(Vec3::X).x - 0.2).abs() < 1e-4);
        assert!((tovar.support(Vec3::Y).y - 0.7).abs() < 1e-4);

        // Частичный набор: задан только радиус, остальное — по умолчанию.
        let d = CylinderFactory::default();
        let tovar = create_tovar(TovarShape::Cylinder, &[0.1]);
        assert!((tovar.mass() - d.mass).abs() < 1e-6);
        assert!((tovar.support(Vec3::X).x - 0.1).abs() < 1e-4);
        assert!((tovar.support(Vec3::Y).y - d.height / 2.0).abs() < 1e-4);

        // Коробка: высота — пятый параметр, масса — шестой.
        let tovar = create_tovar(TovarShape::Korobka, &[1.0, 0.0, 0.0, 1.0, 0.8, 3.0]);
        assert!((tovar.mass() - 3.0).abs() < 1e-6);
        assert!((tovar.support(Vec3::Z).z - 0.4).abs() < 1e-4);
    }

    /// Лишние параметры — ошибка, а не молчаливое игнорирование.
    #[test]
    #[should_panic]
    fn create_tovar_rejects_extra_params() {
        create_tovar(TovarShape::Cylinder, &[0.2, 1.4, 7.0, 9.9]);
    }

    #[test]
    fn cylinder_factory_kinds() {
        let factory = CylinderFactory::default();
        let korobka = factory.create(TovarKind::Korobka);
        let konvert = factory.create(TovarKind::Konvert);
        assert!(konvert.mass() < korobka.mass());
        // Диск-конверт: штрих-код на торце-плоскости.
        assert!(konvert.barcode().normal.y.abs() > 0.9);
    }
}
