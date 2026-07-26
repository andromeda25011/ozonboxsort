//! Демо: товары из примитивов Bevy — простые (параллелограмм, цилиндр)
//! и составные (лампа, стол, гантель, кастрюля, тубус, упаковка банок,
//! сборная посылка, канистра). Объекты падают под гравитацией
//! и сталкиваются с полом по импульсной формуле твёрдого тела.
//!
//! Управление:
//!   R — manipulate: поворот примерно на одну грань вокруг мировой оси Y
//!       (4 рад/с; длительность вычисляется через
//!       `ManipulateConditions::for_face_turn`, к следующему возможному
//!       месту штрих-кода)
//!   T — manipulate: то же вокруг мировой оси X
//!   N — noise: толчок в случайную горизонтальную сторону (импульс 1.5 Н·с)
//!   S — scan: попытка считать штрих-код (код должен быть наверху)
//!   Пробел — остановить движение
//!   I — вывести в консоль грани и состояние штрих-кода

use bevy::ecs::component::Mutable;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use libobj::{
    BundleTovar, CanPackTovar, CanisterTovar, CylinderFactory, CylinderTovar, DumbbellTovar,
    LampTovar, ManipulateConditions, ParallelogramFactory, ParallelogramTovar, PotTovar,
    ScanError, TableTovar, Tovar, TovarFactory, TovarKind, TovarPhysicsPlugin, TubusTovar,
};

/// Цвет фона сцены; он же — цвет тумана вдали (туман «растворяет» края
/// пола в фоне, а не обрезает их).
const BACKDROP: Color = Color::srgb(0.09, 0.10, 0.13);

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "libobj — сортировка посылок".into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(BACKDROP))
        // Мягкая холодная подсветка теней: без неё тени от единственного
        // источника света проваливаются в чёрное.
        .insert_resource(AmbientLight {
            color: Color::srgb(0.72, 0.78, 0.90),
            brightness: 220.0,
            ..default()
        })
        .add_plugins(TovarPhysicsPlugin::<ParallelogramTovar>::default())
        .add_plugins(TovarPhysicsPlugin::<CylinderTovar>::default())
        .add_plugins(TovarPhysicsPlugin::<LampTovar>::default())
        .add_plugins(TovarPhysicsPlugin::<TableTovar>::default())
        .add_plugins(TovarPhysicsPlugin::<DumbbellTovar>::default())
        .add_plugins(TovarPhysicsPlugin::<PotTovar>::default())
        .add_plugins(TovarPhysicsPlugin::<TubusTovar>::default())
        .add_plugins(TovarPhysicsPlugin::<CanPackTovar>::default())
        .add_plugins(TovarPhysicsPlugin::<BundleTovar>::default())
        .add_plugins(TovarPhysicsPlugin::<CanisterTovar>::default())
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                keyboard_control::<ParallelogramTovar>,
                keyboard_control::<CylinderTovar>,
                keyboard_control::<LampTovar>,
                keyboard_control::<TableTovar>,
                keyboard_control::<DumbbellTovar>,
                keyboard_control::<PotTovar>,
                keyboard_control::<TubusTovar>,
                keyboard_control::<CanPackTovar>,
                keyboard_control::<BundleTovar>,
                keyboard_control::<CanisterTovar>,
            ),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fonts: ResMut<Assets<Font>>,
) {
    // Камера; туман тем же цветом, что фон, — дальний край пола плавно
    // растворяется вместо жёсткой кромки.
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 4.8, 11.5).looking_at(Vec3::new(0.0, 0.7, 0.8), Vec3::Y),
        DistanceFog {
            color: BACKDROP,
            falloff: FogFalloff::Linear {
                start: 24.0,
                end: 55.0,
            },
            ..default()
        },
    ));

    // Ключевой тёплый свет с тенями и холодная заполняющая подсветка с
    // противоположной стороны — обычная двухточечная схема, объём без
    // пересвеченных «плоских» граней.
    commands.spawn((
        DirectionalLight {
            illuminance: 9_500.0,
            color: Color::srgb(1.0, 0.96, 0.88),
            shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(6.0, 10.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        PointLight {
            intensity: 250_000.0,
            color: Color::srgb(0.65, 0.75, 1.0),
            range: 30.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(-7.0, 6.0, -4.0),
    ));

    // Пол: большой бетонный, край уходит в туман.
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(60.0, 60.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.30, 0.31, 0.34),
            perceptual_roughness: 0.95,
            ..default()
        })),
    ));

    // «Ленты» сортировки под двумя рядами товаров: тёмные полосы, утоплены
    // в пол (верх на 2 мм выше плоскости пола — иначе z-fighting), по краям
    // — светящаяся янтарная разметка. Чистая декорация: физический пол
    // остаётся y = 0.
    let belt_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.13, 0.13, 0.15),
        perceptual_roughness: 0.9,
        ..default()
    });
    let marking_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.20, 0.16, 0.02),
        emissive: LinearRgba::rgb(1.4, 1.05, 0.18),
        perceptual_roughness: 0.6,
        ..default()
    });
    let belt_mesh = meshes.add(Cuboid::new(14.0, 0.05, 1.9));
    let marking_mesh = meshes.add(Cuboid::new(14.0, 0.02, 0.06));
    for row_z in [0.0, 2.5] {
        commands.spawn((
            Mesh3d(belt_mesh.clone()),
            MeshMaterial3d(belt_material.clone()),
            Transform::from_xyz(0.0, -0.023, row_z),
        ));
        for side in [-1.0f32, 1.0] {
            commands.spawn((
                Mesh3d(marking_mesh.clone()),
                MeshMaterial3d(marking_material.clone()),
                Transform::from_xyz(0.0, -0.006, row_z + side * 0.98),
            ));
        }
    }

    // Простые товары создают абстрактные фабрики: коробка, конверт
    // (высота стремится к нулю) и цилиндр. Штрих-код у каждого — на
    // случайном считываемом месте.
    //
    // Параллелограмм — призма с толщиной по локальной оси Z (грани
    // «front»/«back»); без поворота эта ось смотрит вбок, и объект падает
    // на ребро вместо широкой грани. Поворот на 90° вокруг X ставит его
    // на «front»/«back» сразу — как коробка/конверт легли бы в жизни.
    // У конверта (высота почти 0) без этого поворота устойчивого падения
    // на грань почти не происходит: тонкая пластина, поставленная на
    // ребро, вращается на грани баланса, а не переваливается.
    let parallelogram_rest = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let parallelograms = ParallelogramFactory::default();
    parallelograms.create(TovarKind::Korobka).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(-5.5, 1.5, 0.0).with_rotation(parallelogram_rest),
    );
    parallelograms.create(TovarKind::Konvert).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(-3.3, 1.5, 0.0).with_rotation(parallelogram_rest),
    );

    let cylinders = CylinderFactory::default();
    cylinders.create(TovarKind::Korobka).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(-1.1, 1.5, 0.0),
    );

    // Составные товары: лампа, стол и гантель — каждый из нескольких
    // примитивов, со своим местом штрих-кода.
    LampTovar::standard(3.0).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(1.1, 1.5, 0.0),
    );
    TableTovar::standard(8.0).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(3.3, 1.5, 0.0),
    );
    DumbbellTovar::standard(5.0).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(5.5, 1.5, 0.0),
    );

    // Второй ряд (ближе к камере): формы-посылки — кастрюля, тубус,
    // упаковка банок, сборная посылка, канистра.
    PotTovar::standard(2.5).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(-4.4, 1.5, 2.5),
    );
    TubusTovar::standard(0.8).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(-2.2, 1.5, 2.5),
    );
    CanPackTovar::standard(3.0).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(0.0, 1.5, 2.5),
    );
    BundleTovar::standard(4.0).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(2.2, 1.5, 2.5),
    );
    CanisterTovar::standard(3.5).spawn(
        &mut commands,
        &mut meshes,
        &mut materials,
        Transform::from_xyz(4.4, 1.5, 2.5),
    );

    // Подсказка на экране. Дефолтный шрифт Bevy не содержит кириллических
    // глифов — русский текст рисовался квадратами, поэтому в пример вшит
    // DejaVu Sans (свободная лицензия Bitstream Vera, файл рядом с
    // примером).
    let font = fonts.add(
        Font::try_from_bytes(include_bytes!("assets/fonts/DejaVuSans.ttf").to_vec())
            .expect("DejaVuSans.ttf — валидный TTF"),
    );

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(14.0),
                left: Val::Px(14.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(7.0),
                padding: UiRect::axes(Val::Px(16.0), Val::Px(12.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.04, 0.07, 0.78)),
            BorderRadius::all(Val::Px(10.0)),
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("libobj — сортировка посылок"),
                TextFont {
                    font: font.clone(),
                    font_size: 21.0,
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.84, 0.35)),
            ));
            panel.spawn((
                Text::new(
                    "R — повернуть вокруг вертикали (5% шанс повредить код)\n\
                     T — повернуть вокруг горизонтали\n\
                     N — толчок в случайную сторону\n\
                     S — сканировать штрих-код (код должен смотреть вверх)\n\
                     Пробел — остановить всё,  I — грани и код в консоль",
                ),
                TextFont {
                    font,
                    font_size: 15.0,
                    ..default()
                },
                TextColor(Color::srgb(0.90, 0.92, 0.95)),
            ));
        });
}

/// Угловая скорость manipulate, рад/с.
const MANIPULATE_ANGULAR_SPEED: f32 = 4.0;

/// Импульс толчка noise, Н·с.
const NOISE_FORCE: f32 = 1.5;

fn keyboard_control<T: Tovar + Component<Mutability = Mutable>>(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut query: Query<(&Transform, &mut T)>,
) {
    for (transform, mut tovar) in &mut query {
        if keys.just_pressed(KeyCode::KeyR) {
            let conditions = ManipulateConditions::for_face_turn(Vec3::Y, MANIPULATE_ANGULAR_SPEED);
            let duration = conditions.duration;
            tovar.manipulate(conditions);
            info!("manipulate: ось Y, угловая скорость {MANIPULATE_ANGULAR_SPEED} рад/с, {duration:.2} с");
        }
        if keys.just_pressed(KeyCode::KeyT) {
            let conditions = ManipulateConditions::for_face_turn(Vec3::X, MANIPULATE_ANGULAR_SPEED);
            let duration = conditions.duration;
            tovar.manipulate(conditions);
            info!("manipulate: ось X, угловая скорость {MANIPULATE_ANGULAR_SPEED} рад/с, {duration:.2} с");
        }
        if keys.just_pressed(KeyCode::KeyN) {
            // Псевдослучайное горизонтальное направление из времени.
            let angle = time.elapsed_secs() * 7.31;
            let dir = Vec3::new(angle.cos(), 0.0, angle.sin());
            tovar.noise(dir, NOISE_FORCE);
            info!("noise: направление {dir:.2?}, импульс {NOISE_FORCE} Н·с");
        }
        if keys.just_pressed(KeyCode::KeyS) {
            match tovar.scan(transform) {
                Ok(()) => info!("scan: успех"),
                Err(ScanError::BarcodeNotUp) => {
                    info!("scan: штрих-код не наверху — сканер его не видит");
                }
                Err(ScanError::ReadFailed) => info!(
                    "scan: не считался (повреждение {:.0}%)",
                    tovar.barcode().damage * 100.0
                ),
            }
        }
        if keys.just_pressed(KeyCode::Space) {
            let body = tovar.body_mut();
            body.linear_velocity = Vec3::ZERO;
            body.angular_velocity = Vec3::ZERO;
            body.active_manipulation = None;
            info!("стоп");
        }
        if keys.just_pressed(KeyCode::KeyI) {
            for (i, face) in tovar.faces().iter().enumerate() {
                info!(
                    "грань {i} «{}»: центр {:.2?}, нормаль {:.2?}",
                    face.name,
                    face.center(),
                    face.normal
                );
            }
            let barcode = tovar.barcode();
            info!(
                "штрих-код: грань {}, позиция {:.2?}, размер {:.2?}, повреждение {:.0}%",
                barcode.face_index,
                barcode.local_position,
                barcode.size,
                barcode.damage * 100.0
            );
        }
    }
}
