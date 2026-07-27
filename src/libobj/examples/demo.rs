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
//!   P — превью товара: включает и выключает карточку в углу экрана, где
//!       выбранный товар показан отдельно от сцены и медленно вращается
//!   [ / ] — предыдущий/следующий товар в превью
//!   Пробел — остановить движение
//!   I — вывести в консоль грани и состояние штрих-кода

use bevy::camera::visibility::RenderLayers;
use bevy::ecs::component::Mutable;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::ui::UiTargetCamera;
use libobj::{
    despawn_preview_overlay, spawn_preview_overlay, BundleTovar, CanPackTovar, CanisterTovar,
    CylinderFactory, CylinderTovar, DumbbellTovar, LampTovar, ManipulateConditions,
    ParallelogramFactory, ParallelogramTovar, PotTovar, PreviewOptions, PreviewOverlay,
    PreviewOverlayPlugin, PreviewSpawnSet, ScanError, TableTovar, Tovar, TovarFactory, TovarKind,
    TovarPhysicsPlugin, TubusTovar,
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
        // Встроенное превью: вращение товара на подиуме и подгонка
        // прямоугольника превью-камеры под окно.
        .add_plugins(PreviewOverlayPlugin)
        .init_resource::<PreviewPick>()
        .init_resource::<PreviewShown>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                // В наборе `PreviewSpawnSet`: системы плагина превью идут
                // после неё, чтобы доводить до ума уже созданные сущности.
                preview_control.in_set(PreviewSpawnSet),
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
    //
    // Слой рендера явно ограничен нулевым: иначе основная камера видела бы и
    // сцену превью (товар с подиумом стоят в начале координат, прямо посреди
    // ряда товаров).
    let main_camera = commands
        .spawn((
            Camera3d::default(),
            Transform::from_xyz(0.0, 4.8, 11.5).looking_at(Vec3::new(0.0, 0.7, 0.8), Vec3::Y),
            RenderLayers::layer(0),
            DistanceFog {
                color: BACKDROP,
                falloff: FogFalloff::Linear {
                    start: 24.0,
                    end: 55.0,
                },
                ..default()
            },
        ))
        .id();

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

    // «Ленты» сортировки под двумя рядами товаров: тёмные полосы, по краям —
    // светящаяся янтарная разметка. Чистая декорация: физический пол остаётся
    // y = 0, столкновений у лент нет.
    //
    // Плоскости, а не параллелепипеды: объём лентам не нужен (сверху видна
    // только верхняя грань), зато он мешает — подняв ленту над полом, мы
    // утапливаем в неё товары (они лежат на y = 0, то есть НИЖЕ её
    // поверхности; конверт высотой 1 мм проваливался целиком), а опустив —
    // выставляем напоказ нижнее ребро, торчащее из-под пола.
    //
    // Подняты над полом на доли миллиметра. Одного `depth_bias` для
    // копланарных поверхностей мало: спор за z-буфер он решает неустойчиво,
    // и результат зависит от угла обзора — у ближней к камере ленты угол к
    // полу самый острый, поэтому именно она проигрывала и пропадала под ним.
    // Подъём же на `BELT_LIFT` разводит поверхности физически, а товарам он
    // не мешает: он на три порядка меньше даже конверта.
    let belt_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.13, 0.13, 0.15),
        perceptual_roughness: 0.9,
        depth_bias: 1.0,
        ..default()
    });
    let marking_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.20, 0.16, 0.02),
        emissive: LinearRgba::rgb(1.4, 1.05, 0.18),
        perceptual_roughness: 0.6,
        // Разметка поверх ленты — смещение больше, чем у неё.
        depth_bias: 2.0,
        ..default()
    });

    /// Подъём ленты над полом, м. Заметно больше погрешности z-буфера и на
    /// три порядка меньше высоты конверта (1 мм) — товары на ленте лежат, а
    /// не тонут в ней.
    const BELT_LIFT: f32 = 1e-4;

    let belt_mesh = meshes.add(Plane3d::default().mesh().size(14.0, 1.9));
    let marking_mesh = meshes.add(Plane3d::default().mesh().size(14.0, 0.06));
    for row_z in [0.0, 2.5] {
        commands.spawn((
            Mesh3d(belt_mesh.clone()),
            MeshMaterial3d(belt_material.clone()),
            Transform::from_xyz(0.0, BELT_LIFT, row_z),
        ));
        for side in [-1.0f32, 1.0] {
            commands.spawn((
                Mesh3d(marking_mesh.clone()),
                MeshMaterial3d(marking_material.clone()),
                // Разметка ещё чуть выше ленты — тем же приёмом.
                Transform::from_xyz(0.0, BELT_LIFT * 2.0, row_z + side * 0.98),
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

    // Рёбра основания перпендикулярны — то есть прямоугольная коробка, а не
    // скошенная призма. Фабрика по умолчанию даёт именно параллелограмм
    // (`edge_b` со сдвигом по X), что показывает общий случай формы, но для
    // склада уместнее обычная коробка с прямыми углами.
    let parallelograms = ParallelogramFactory {
        edge_a: Vec2::new(1.4, 0.0),
        edge_b: Vec2::new(0.0, 0.9),
        ..default()
    };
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

    // Образцы для превью — по одному на каждую форму сцены, в том же
    // порядке, в каком товары стоят на лентах слева направо. Живут
    // отдельными сущностями без визуала: превью строит картинку само.
    let samples: Vec<Box<dyn Tovar + Send + Sync>> = vec![
        // Та же прямоугольная коробка, что стоит в сцене.
        Box::new(parallelograms.create(TovarKind::Korobka)),
        Box::new(parallelograms.create(TovarKind::Konvert)),
        Box::new(CylinderFactory::default().create(TovarKind::Korobka)),
        Box::new(LampTovar::standard(3.0)),
        Box::new(TableTovar::standard(8.0)),
        Box::new(DumbbellTovar::standard(5.0)),
        Box::new(PotTovar::standard(2.5)),
        Box::new(TubusTovar::standard(0.8)),
        Box::new(CanPackTovar::standard(3.0)),
        Box::new(BundleTovar::standard(4.0)),
        Box::new(CanisterTovar::standard(3.5)),
    ];
    for (order, tovar) in samples.into_iter().enumerate() {
        commands.spawn(PreviewTarget { order, tovar });
    }

    // Подсказка на экране. Дефолтный шрифт Bevy не содержит кириллических
    // глифов — русский текст рисовался квадратами, поэтому в библиотеку вшит
    // DejaVu Sans (свободная лицензия Bitstream Vera, `assets/fonts` в корне
    // крейта — тот же файл использует превью товара).
    let font = fonts.add(
        Font::try_from_bytes(include_bytes!("../assets/fonts/DejaVuSans.ttf").to_vec())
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
            // Панель привязана к основной камере явно. Без этого UI уходит
            // к камере с наибольшим `order` — то есть к превью-камере, как
            // только та появляется, — и подсказка прыгает из левого верхнего
            // угла окна в левый верхний угол карточки превью.
            UiTargetCamera(main_camera),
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
                     P — превью товара вкл/выкл,  [ ] — другой товар\n\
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

/// Товар-образец для превью: отдельный экземпляр той же формы, что стоит в
/// сцене.
///
/// Именно экземпляр, а не ссылка на товар из сцены: товары живут в ECS как
/// компоненты РАЗНЫХ типов (`LampTovar`, `PotTovar`, …), и одним запросом их
/// как `&dyn Tovar` не собрать — пришлось бы держать десяток generic-систем
/// только ради выбора «следующего». Образец же хранится трейт-объектом, и
/// список получается один.
///
/// Расхождение с товаром сцены превью не мешает: оно показывает форму как
/// в каталоге — до всех падений, поворотов и повреждений штрих-кода.
#[derive(Component)]
struct PreviewTarget {
    /// Порядковый номер — задаёт стабильный порядок перебора клавишами.
    order: usize,
    tovar: Box<dyn Tovar + Send + Sync>,
}

/// Доля окна под картинку превью — четверть ширины и трети высоты: заметно,
/// но не закрывает сцену.
const PREVIEW_VIEWPORT: Vec2 = Vec2::new(0.26, 0.34);

/// Какой по счёту товар сцены показывать в превью. Меняется клавишами
/// «[» и «]», так что перебрать можно все, не перезапуская демо.
#[derive(Resource, Default)]
struct PreviewPick(usize);

/// Открыт ли сейчас оверлей превью.
#[derive(Resource, Default)]
struct PreviewShown(bool);

/// P — показать/убрать превью выбранного товара, «[» и «]» — выбрать другой.
///
/// Превью снимается и собирается заново на каждое переключение: сцена
/// маленькая, а так не нужно ни хранить ссылки на сущности превью, ни
/// разбираться, что именно в нём поменялось.
fn preview_control(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    overlay: Query<Entity, With<PreviewOverlay>>,
    tovars: Query<&PreviewTarget>,
    mut pick: ResMut<PreviewPick>,
    mut shown: ResMut<PreviewShown>,
) {
    let toggled = keys.just_pressed(KeyCode::KeyP);
    let stepped = keys.just_pressed(KeyCode::BracketLeft) as i32
        - keys.just_pressed(KeyCode::BracketRight) as i32;

    if !toggled && stepped == 0 {
        return;
    }

    // Порядок товаров в запросе ECS не гарантирован, поэтому список
    // сортируется по заранее присвоенному номеру — иначе «следующий товар»
    // прыгал бы произвольно от запуска к запуску.
    let mut targets: Vec<&PreviewTarget> = tovars.iter().collect();
    targets.sort_by_key(|t| t.order);
    if targets.is_empty() {
        return;
    }

    if stepped != 0 {
        let len = targets.len() as i32;
        pick.0 = ((pick.0 as i32 - stepped).rem_euclid(len)) as usize;
    }

    // Старое превью убирается в любом случае: и когда его закрывают, и когда
    // на его месте нужно построить превью другого товара.
    let was_open = despawn_preview_overlay(&mut commands, &overlay);

    // P закрывает открытое превью; «[»/«]» его, наоборот, оставляют открытым
    // и лишь меняют товар.
    shown.0 = if toggled { !was_open } else { was_open };
    if !shown.0 {
        info!("превью убрано");
        return;
    }

    let target = targets[pick.0.min(targets.len() - 1)];
    spawn_preview_overlay(
        target.tovar.as_ref(),
        PREVIEW_VIEWPORT,
        &mut commands,
        &mut meshes,
        &mut materials,
        &PreviewOptions::default(),
    );
    info!(
        "превью: {} ({} из {})",
        target.tovar.name(),
        pick.0 + 1,
        targets.len(),
    );
}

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
