//! `libobj` — интерфейс «товар» ([`Tovar`]) и его наследники:
//! параллелограмм ([`ParallelogramTovar`]) и цилиндр ([`CylinderTovar`])
//! на примитивах Bevy.
//!
//! - [`Tovar::manipulate`] — вращает объект по заданным условиям в
//!   соответствии с физикой (крутящий момент, момент инерции, демпфирование);
//!   с шансом [`MANIPULATE_DAMAGE_CHANCE`] (5 %) повреждает штрих-код на
//!   случайный процент;
//! - [`Tovar::noise`] — толкает объект в сторону с заданной силой (импульс);
//! - [`Tovar::scan`] — считывает штрих-код: сначала проверяется, что код
//!   находится наверху объекта, затем разыгрывается успех; вероятность
//!   падает с ростом повреждения ([`Barcode::damage`]), а при повреждении
//!   не ниже [`BARCODE_FAIL_THRESHOLD`] считывание всегда неудачно;
//! - у объекта хранятся его грани ([`Face`]) и штрих-код ([`Barcode`]),
//!   который при создании клеится в случайное считываемое место: на
//!   плоской грани — целиком внутри неё, на боку цилиндра — с ограничением
//!   дуги изгиба;
//! - объекты создаются абстрактной фабрикой ([`TovarFactory`]) по виду
//!   [`TovarKind`]: [`TovarKind::Korobka`] — полный объект,
//!   [`TovarKind::Konvert`] — он же с высотой, стремящейся к нулю.
//!
//! Физику интегрирует [`TovarPhysicsPlugin`], generic по любому компоненту,
//! реализующему [`Tovar`]:
//!
//! ```no_run
//! use bevy::prelude::*;
//! use libobj::{ParallelogramTovar, TovarPhysicsPlugin};
//!
//! App::new()
//!     .add_plugins(DefaultPlugins)
//!     .add_plugins(TovarPhysicsPlugin::<ParallelogramTovar>::default())
//!     .run();
//! ```

pub mod cylinder;
pub mod factory;
pub mod parallelogram;
pub mod rng;
pub mod tovar;

pub use cylinder::CylinderTovar;
pub use factory::{
    CylinderFactory, ParallelogramFactory, TovarFactory, TovarKind, KONVERT_HEIGHT,
};
pub use parallelogram::ParallelogramTovar;
pub use tovar::{
    ActiveManipulation, Barcode, Face, ManipulateConditions, RigidBody, ScanError, Tovar,
    TovarPhysicsPlugin, BARCODE_FAIL_THRESHOLD, MANIPULATE_DAMAGE_CHANCE, SCAN_UP_MIN_COS,
};
