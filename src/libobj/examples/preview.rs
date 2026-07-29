//! Превью одного товара: `Tovar::preview` открывает окно, где выбранный
//! товар показан сам по себе — по центру кадра, с камерой под его габариты,
//! медленно вращающийся, с подписью характеристик.
//!
//! Запуск (форма — необязательный аргумент, по умолчанию канистра):
//!
//! ```text
//! cargo run --example preview -- canister
//! cargo run --example preview -- lamp
//! ```

use libobj::{
    BundleTovar, CanPackTovar, CanisterTovar, CylinderFactory, DumbbellTovar, LampTovar,
    ParallelogramFactory, PotTovar, TableTovar, Tovar, TovarFactory, TovarKind, TovarShape,
    TubusTovar,
};

const SHAPES_HELP: &str = "korobka, konvert, cylinder, lamp, table, dumbbell, \
                           pot, tubus, canpack, bundle, canister";

fn main() {
    let arg = std::env::args().nth(1);
    let shape = match arg.as_deref() {
        None => TovarShape::Canister,
        Some(name) => match parse_shape(name) {
            Some(shape) => shape,
            None => {
                eprintln!("неизвестная форма «{name}»; доступны: {SHAPES_HELP}");
                std::process::exit(2);
            }
        },
    };

    // `preview` требует `Self: Sized` (товар уезжает в сцену по значению),
    // поэтому здесь конкретные типы, а не `Box<dyn Tovar>` из `create_tovar`.
    // Параметры — типовые: превью показывает товар «как с витрины».
    match shape {
        TovarShape::Korobka => ParallelogramFactory::default()
            .create(TovarKind::Korobka)
            .preview(),
        TovarShape::Konvert => ParallelogramFactory::default()
            .create(TovarKind::Konvert)
            .preview(),
        TovarShape::Cylinder => CylinderFactory::default()
            .create(TovarKind::Korobka)
            .preview(),
        TovarShape::Lamp => LampTovar::standard(3.0).preview(),
        TovarShape::Table => TableTovar::standard(8.0).preview(),
        TovarShape::Dumbbell => DumbbellTovar::standard(5.0).preview(),
        TovarShape::Pot => PotTovar::standard(2.5).preview(),
        TovarShape::Tubus => TubusTovar::standard(0.8).preview(),
        TovarShape::CanPack => CanPackTovar::standard(3.0).preview(),
        TovarShape::Bundle => BundleTovar::standard(4.0).preview(),
        TovarShape::Canister => CanisterTovar::standard(3.5).preview(),
    }
}

fn parse_shape(name: &str) -> Option<TovarShape> {
    Some(match name.to_ascii_lowercase().as_str() {
        "korobka" => TovarShape::Korobka,
        "konvert" => TovarShape::Konvert,
        "cylinder" => TovarShape::Cylinder,
        "lamp" => TovarShape::Lamp,
        "table" => TovarShape::Table,
        "dumbbell" => TovarShape::Dumbbell,
        "pot" => TovarShape::Pot,
        "tubus" => TovarShape::Tubus,
        "canpack" => TovarShape::CanPack,
        "bundle" => TovarShape::Bundle,
        "canister" => TovarShape::Canister,
        _ => return None,
    })
}
