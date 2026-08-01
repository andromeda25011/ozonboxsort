//! `libobj` — интерфейс «товар» ([`Tovar`]) и его наследники на
//! примитивах Bevy:
//!
//! - простые: параллелограмм ([`ParallelogramTovar`]) и цилиндр
//!   ([`CylinderTovar`]);
//! - составные (несколько примитивов, см. [`composite`]): лампа
//!   ([`LampTovar`] — цилиндр и два параллелепипеда), стол
//!   ([`TableTovar`] — столешница и четыре ножки-цилиндра), гантель
//!   ([`DumbbellTovar`] — гриф и два диска), кастрюля ([`PotTovar`] —
//!   корпус и две ручки), тубус ([`TubusTovar`] — корпус и две заглушки),
//!   упаковка банок ([`CanPackTovar`] — блок 2×3 банок в термоплёнке),
//!   сборная посылка ([`BundleTovar`] — две стянутые коробки), канистра
//!   ([`CanisterTovar`] — корпус и горлышко с крышкой).
//!
//! Возможности:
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
//! - штрих-код ([`Barcode`]) при создании клеится в случайное считываемое
//!   место — у каждой формы своя логика размещения (плоская грань целиком,
//!   бок цилиндра с ограничением дуги, основание лампы, столешница,
//!   торец диска гантели);
//! - у составных тел масса распределяется по объёмам примитивов, момент
//!   инерции считается по теореме Штейнера, а столкновения используют
//!   опорную функцию ([`Tovar::support`]) и полную импульсную формулу
//!   твёрдого тела (плечо, вращательный член) — см. [`tovar`] и
//!   [`composite`];
//! - объекты создаются абстрактной фабрикой ([`TovarFactory`]) по виду
//!   [`TovarKind`]: [`TovarKind::Korobka`] — полный объект,
//!   [`TovarKind::Konvert`] — он же с высотой, стремящейся к нулю;
//! - параметризованный фабричный метод ([`create_tovar`]) первым
//!   аргументом принимает элемент перечисления [`TovarShape`] (все формы,
//!   включая составные), остальными — параметры создания (срез `f32`,
//!   хвост можно опустить — возьмутся типовые значения) и возвращает
//!   готовый объект как трейт-объект `Box<dyn Tovar>`.
//!
//! Физику (гравитация, интеграция, столкновение с полом) интегрирует
//! [`TovarPhysicsPlugin`], generic по любому компоненту, реализующему
//! [`Tovar`]:
//!
//! ```no_run
//! use bevy::prelude::*;
//! use libobj::{LampTovar, ParallelogramTovar, TovarPhysicsPlugin};
//!
//! App::new()
//!     .add_plugins(DefaultPlugins)
//!     .add_plugins(TovarPhysicsPlugin::<ParallelogramTovar>::default())
//!     .add_plugins(TovarPhysicsPlugin::<LampTovar>::default())
//!     .run();
//! ```

pub mod bundle;
pub mod canister;
pub mod canpack;
pub mod composite;
pub mod cylinder;
pub mod dumbbell;
pub mod factory;
pub mod lamp;
pub mod parallelogram;
pub mod pot;
pub mod preview;
pub mod rng;
pub mod table;
pub mod tovar;
pub mod trace;
pub mod tubus;

pub use bundle::BundleTovar;
pub use canister::CanisterTovar;
pub use canpack::CanPackTovar;
pub use composite::{CompositeBody, Primitive};
pub use cylinder::CylinderTovar;
pub use dumbbell::DumbbellTovar;
pub use factory::{
    create_tovar, CylinderFactory, ParallelogramFactory, TovarFactory, TovarKind, TovarShape,
    KONVERT_HEIGHT,
};
pub use lamp::LampTovar;
pub use parallelogram::ParallelogramTovar;
pub use pot::PotTovar;
pub use preview::{
    despawn_preview_overlay, spawn_preview_overlay, PreviewOptions, PreviewOverlay,
    PreviewCorner, PreviewOverlayPlugin, PreviewSpawnSet, PREVIEW_BACKDROP, PREVIEW_LAYER,
    PREVIEW_TURN_SPEED,
};
pub use table::TableTovar;
pub use tovar::{
    ActiveManipulation, Barcode, Face, ManipulateConditions, RigidBody, ScanError, Tovar,
    TovarPhysicsPlugin, BARCODE_FAIL_THRESHOLD, FACE_TURN_ANGLE, FLOOR_Y, GRAVITY,
    MANIPULATE_DAMAGE_CHANCE, MANIPULATE_DAMAGE_MAX, MANIPULATE_DAMAGE_MIN, RESTITUTION,
    SCAN_UP_MIN_COS,
};
pub use trace::{operation_trace_enabled, set_operation_trace};
pub use tubus::TubusTovar;
