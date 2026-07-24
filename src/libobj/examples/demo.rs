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
use bevy::prelude::*;
use libobj::{
    BundleTovar, CanPackTovar, CanisterTovar, CylinderFactory, CylinderTovar, DumbbellTovar,
    LampTovar, ManipulateConditions, ParallelogramFactory, ParallelogramTovar, PotTovar,
    ScanError, TableTovar, Tovar, TovarFactory, TovarKind, TovarPhysicsPlugin, TubusTovar,
};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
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
) {
    // Камера и свет.
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 4.5, 11.0).looking_at(Vec3::new(0.0, 0.8, 0.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 8.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // Пол.
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(20.0, 20.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.3, 0.35, 0.3),
            perceptual_roughness: 1.0,
            ..default()
        })),
    ));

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

    // Подсказка на экране.
    commands.spawn((
        Text::new(
            "R — manipulate (вращение вокруг Y, 5% шанс повредить код)\n\
             T — manipulate (вращение вокруг X)\n\
             N — noise (толчок в сторону)\n\
             S — scan (считать штрих-код: он должен быть наверху)\n\
             Пробел — стоп, I — инфо о гранях и штрих-коде",
        ),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.0),
            left: Val::Px(12.0),
            ..default()
        },
    ));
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
