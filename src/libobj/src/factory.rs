//! Абстрактная фабрика товаров.
//!
//! [`TovarKind`] перечисляет виды создаваемых объектов, [`TovarFactory`] —
//! интерфейс фабрики, [`ParallelogramFactory`] — конкретная фабрика,
//! создающая коробки и конверты на основе [`ParallelogramTovar`],
//! [`CylinderFactory`] — фабрика цилиндрических товаров ([`CylinderTovar`]).

use bevy::ecs::component::Mutable;
use bevy::prelude::*;

use crate::cylinder::CylinderTovar;
use crate::parallelogram::ParallelogramTovar;
use crate::tovar::Tovar;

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
