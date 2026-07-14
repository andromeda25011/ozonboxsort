//! `libobj` — интерфейс «товар» ([`Tovar`]) и его базовый наследник
//! в виде параллелограмма ([`ParallelogramTovar`]) на примитивах Bevy.
//!
//! - [`Tovar::manipulate`] — вращает объект по заданным условиям в
//!   соответствии с физикой (крутящий момент, момент инерции, демпфирование);
//! - [`Tovar::noise`] — толкает объект в сторону с заданной силой (импульс);
//! - у объекта хранятся его грани ([`Face`]) и положение штрих-кода ([`Barcode`]);
//! - объекты создаются абстрактной фабрикой ([`TovarFactory`]) по виду
//!   [`TovarKind`]: [`TovarKind::Korobka`] — полный параллелограмм,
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



pub mod factory;
pub mod parallelogram;
pub mod tovar;

pub use factory::{ParallelogramFactory, TovarFactory, TovarKind, KONVERT_HEIGHT};
pub use parallelogram::ParallelogramTovar;
pub use tovar::{
    ActiveManipulation, Barcode, Face, ManipulateConditions, RigidBody, Tovar, TovarPhysicsPlugin,
};
