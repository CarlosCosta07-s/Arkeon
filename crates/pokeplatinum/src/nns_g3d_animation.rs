//! Integração do objeto NNSG3dAnmObj com o parser de NSBCA e o modelo Eidos.
//!
//! O modelo é emprestado do sidecar C e continua sendo o dono da hierarquia.
//! O BCA0 é analisado e materializado durante a inicialização; o frame do
//! NNSG3dAnmObj continua sendo a fonte do relógio, como no NitroSystem.

use std::ffi::{c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;
use std::slice;

use arkeon_eidos_native::{EidosMatrix4, EidosModelNode};
use arkeon_renderer::{EidosNsbcaAnimation, EidosNsbcaArchive};

const MAX_MODEL_NODES: u32 = 255;
const MAX_NSBCA_BYTES: usize = 64 * 1024 * 1024;
const FX32_ONE: u32 = 1 << 12;
const NNS_ANMOBJ_MAPDATA_EXIST: u16 = 0x0100;

struct NnsBcaAnimation {
    model: NonNull<c_void>,
    animation: EidosNsbcaAnimation,
    nodes: Vec<EidosModelNode>,
    bind_pose: Vec<EidosMatrix4>,
    updates: Vec<(u32, EidosMatrix4)>,
}

unsafe extern "C" {
    fn arkeon_eidos_model_node_count(handle: *const c_void) -> u32;
    fn arkeon_eidos_model_node_info(
        handle: *const c_void,
        index: u32,
        name: *mut c_char,
        flags: *mut u8,
        has_translation: *mut u8,
        has_rotation: *mut u8,
        has_scale: *mut u8,
        rotation_full: *mut u8,
        parent: *mut i32,
        pivot: *mut u16,
        translation: *mut i32,
        scale: *mut i32,
        rotation: *mut i32,
        local: *mut i32,
        world: *mut i32,
    ) -> i32;
    fn arkeon_eidos_model_set_node_local(
        handle: *mut c_void,
        index: u32,
        local_matrix: *const i32,
    ) -> i32;
}

fn read_model_node(model: NonNull<c_void>, index: u32) -> Result<EidosModelNode, ()> {
    let mut name = [0 as c_char; 17];
    let mut flags = 0_u8;
    let mut has_translation = 0_u8;
    let mut has_rotation = 0_u8;
    let mut has_scale = 0_u8;
    let mut rotation_full = 0_u8;
    let mut parent = -1_i32;
    let mut pivot = 0_u16;
    let mut translation = [0_i32; 3];
    let mut scale = [0_i32; 3];
    let mut rotation = [0_i32; 16];
    let mut local = [0_i32; 16];
    let mut world = [0_i32; 16];

    // SAFETY: all output arrays are fixed-size stack buffers; model is a live
    // handle borrowed from the C resource sidecar for the duration of this call.
    let status = unsafe {
        arkeon_eidos_model_node_info(
            model.as_ptr(),
            index,
            name.as_mut_ptr(),
            &mut flags,
            &mut has_translation,
            &mut has_rotation,
            &mut has_scale,
            &mut rotation_full,
            &mut parent,
            &mut pivot,
            translation.as_mut_ptr(),
            scale.as_mut_ptr(),
            rotation.as_mut_ptr(),
            local.as_mut_ptr(),
            world.as_mut_ptr(),
        )
    };
    if status != 0 {
        return Err(());
    }

    let name_bytes = name.iter().map(|byte| *byte as u8).collect::<Vec<_>>();
    let name_end = name_bytes.iter().position(|byte| *byte == 0).unwrap_or(17);
    let node_name = String::from_utf8(name_bytes[..name_end].to_vec()).map_err(|_| ())?;
    if !node_name.is_ascii() {
        return Err(());
    }

    Ok(EidosModelNode {
        index,
        name: node_name,
        flags,
        has_translation: has_translation != 0,
        has_rotation: has_rotation != 0,
        has_scale: has_scale != 0,
        rotation_full: rotation_full != 0,
        parent: u32::try_from(parent).ok(),
        pivot,
        translation,
        scale,
        rotation: EidosMatrix4 { elements: rotation },
        local: EidosMatrix4 { elements: local },
        world: EidosMatrix4 { elements: world },
    })
}

fn set_node_local(model: NonNull<c_void>, index: u32, matrix: &EidosMatrix4) -> Result<(), ()> {
    // SAFETY: the matrix has exactly sixteen fx32 elements and is borrowed only
    // for this call. The model handle is owned by the C sidecar.
    let status = unsafe {
        arkeon_eidos_model_set_node_local(model.as_ptr(), index, matrix.elements.as_ptr())
    };
    if status == 0 { Ok(()) } else { Err(()) }
}

fn make_nns_map_data(targets: impl Iterator<Item = u8>, node_count: usize) -> Result<Vec<u16>, ()> {
    let mut map = Vec::new();
    map.try_reserve_exact(node_count).map_err(|_| ())?;
    map.resize(node_count, 0);

    // Nitro stores one entry per animation track: low bits contain the target
    // node index, and EXIST marks that this animation data slot is populated.
    for (track_index, target_node) in targets.enumerate() {
        if track_index >= node_count || usize::from(target_node) >= node_count {
            return Err(());
        }
        map[track_index] = u16::from(target_node) | NNS_ANMOBJ_MAPDATA_EXIST;
    }
    Ok(map)
}

fn clamp_nitro_frame(frame_fx32: i32, frame_count: u16) -> Result<u32, ()> {
    if frame_count == 0 {
        return Err(());
    }
    let duration = u32::from(frame_count).checked_mul(FX32_ONE).ok_or(())?;
    let max_frame = duration.checked_sub(1).ok_or(())?;
    Ok(u32::try_from(frame_fx32.max(0))
        .map_err(|_| ())?
        .min(max_frame))
}

fn create_animation(
    model: NonNull<c_void>,
    bytes: &[u8],
    animation_index: usize,
) -> Result<NnsBcaAnimation, ()> {
    if bytes.is_empty() || bytes.len() > MAX_NSBCA_BYTES {
        return Err(());
    }

    let archive = EidosNsbcaArchive::parse(bytes).map_err(|_| ())?;
    let animation = archive.animation(animation_index).cloned().ok_or(())?;
    if animation.frame_count == 0 {
        return Err(());
    }

    // SAFETY: model is borrowed from a live C sidecar.
    let node_count = unsafe { arkeon_eidos_model_node_count(model.as_ptr()) };
    if node_count == 0 || node_count > MAX_MODEL_NODES {
        return Err(());
    }

    let capacity = usize::try_from(node_count).map_err(|_| ())?;
    if animation.track_count() > capacity {
        return Err(());
    }

    let mut nodes = Vec::new();
    nodes.try_reserve_exact(capacity).map_err(|_| ())?;
    let mut bind_pose = Vec::new();
    bind_pose.try_reserve_exact(capacity).map_err(|_| ())?;

    for index in 0..node_count {
        let node = read_model_node(model, index)?;
        bind_pose.push(node.local);
        nodes.push(node);
    }

    // Validate the NNS track-to-node table before the C object is published.
    let _ = make_nns_map_data(animation.target_indices(), capacity)?;

    let mut updates = Vec::new();
    updates
        .try_reserve_exact(animation.track_count())
        .map_err(|_| ())?;

    Ok(NnsBcaAnimation {
        model,
        animation,
        nodes,
        bind_pose,
        updates,
    })
}

fn apply_frame(animation: &mut NnsBcaAnimation, frame_fx32: i32) -> Result<usize, ()> {
    // Restore all NSBMD local matrices first. Bones without an animation track
    // must not inherit a pose left by the preceding frame.
    for (index, matrix) in animation.bind_pose.iter().enumerate() {
        set_node_local(
            animation.model,
            u32::try_from(index).map_err(|_| ())?,
            matrix,
        )?;
    }

    let sample_frame = clamp_nitro_frame(frame_fx32, animation.animation.frame_count)?;

    animation.updates.clear();
    for target in animation.animation.target_indices() {
        let index = usize::from(target);
        let node = animation.nodes.get(index).ok_or(())?;
        if let Some(local) = animation
            .animation
            .sample_local_matrix_fx32(node, sample_frame)
            .map_err(|_| ())?
        {
            animation.updates.push((u32::from(target), local));
        }
    }

    for (index, matrix) in &animation.updates {
        set_node_local(animation.model, *index, matrix)?;
    }
    Ok(animation.updates.len())
}

fn restore_pose(animation: &NnsBcaAnimation) -> Result<(), ()> {
    for (index, matrix) in animation.bind_pose.iter().enumerate() {
        set_node_local(
            animation.model,
            u32::try_from(index).map_err(|_| ())?,
            matrix,
        )?;
    }
    Ok(())
}

/// Cria um adaptador para um membro BCA0 completo e um handle Eidos emprestado.
///
/// O arquivo permanece de propriedade do heap Nitro. O parser copia os dados
/// das curvas antes de retornar, portanto o arquivo pode ser liberado depois
/// que o respectivo objeto NNS for removido.
///
/// # Safety
///
/// `model` deve ser um handle de modelo Eidos válido e continuar vivo até que
/// o handle de animação retornado seja destruído. `bytes` deve apontar para
/// `length` bytes legíveis contendo o BCA0 completo durante esta chamada.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBcaCreate(
    model: *mut c_void,
    bytes: *const u8,
    length: usize,
    animation_index: u32,
) -> *mut c_void {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let model = NonNull::new(model).ok_or(())?;
        if bytes.is_null() || length == 0 || length > MAX_NSBCA_BYTES {
            return Err(());
        }
        // SAFETY: the C animation-resource registry guarantees that bytes
        // points to length readable bytes for this synchronous parse.
        let data = unsafe { slice::from_raw_parts(bytes, length) };
        let index = usize::try_from(animation_index).map_err(|_| ())?;
        create_animation(model, data, index)
    }));

    match result {
        Ok(Ok(animation)) => Box::into_raw(Box::new(animation)).cast(),
        Ok(Err(())) | Err(_) => std::ptr::null_mut(),
    }
}

/// Copia mapData no sentido usado pelo Nitro: índice da trilha -> índice do bone.
///
/// # Safety
///
/// `handle` deve ser um handle vivo retornado por
/// `Arkeon_NNS_G3dBcaCreate`. `output` deve apontar para uma região gravável
/// e exclusiva com pelo menos `capacity` elementos `u16`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBcaCopyMapData(
    handle: *const c_void,
    output: *mut u16,
    capacity: u32,
) -> i32 {
    let Some(handle) = NonNull::new(handle.cast_mut()) else {
        return -1;
    };
    if output.is_null() {
        return -1;
    }
    // SAFETY: the handle is created by Arkeon_NNS_G3dBcaCreate and remains
    // owned by the C NNS animation sidecar until its matching free callback.
    let animation = unsafe { handle.cast::<NnsBcaAnimation>().as_ref() };
    let map = match make_nns_map_data(animation.animation.target_indices(), animation.nodes.len()) {
        Ok(map) if map.len() <= usize::try_from(capacity).unwrap_or(0) => map,
        _ => return -1,
    };
    // SAFETY: capacity was checked against the exact map length.
    let output = unsafe { slice::from_raw_parts_mut(output, map.len()) };
    output.copy_from_slice(&map);
    i32::try_from(map.len()).unwrap_or(-1)
}

/// Retorna a duração em fx32 20.12, como NNS_G3dAnmObjGetNumFrame.
///
/// # Safety
///
/// `handle` deve ser nulo ou um handle ainda vivo retornado por
/// `Arkeon_NNS_G3dBcaCreate`; handles destruídos não podem ser reutilizados.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBcaGetNumFrame(handle: *const c_void) -> i32 {
    let Some(handle) = NonNull::new(handle.cast_mut()) else {
        return 0;
    };
    // SAFETY: handle ownership is held by the C animation sidecar.
    let animation = unsafe { handle.cast::<NnsBcaAnimation>().as_ref() };
    i32::from(animation.animation.frame_count) << 12
}

/// Aplica o frame e atualiza a hierarquia local/world no modelo Eidos.
///
/// # Safety
///
/// `handle` deve ser um handle vivo retornado por
/// `Arkeon_NNS_G3dBcaCreate`. O chamador deve garantir acesso exclusivo ao
/// handle e que o modelo emprestado permaneça vivo durante toda a chamada.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBcaApplyFrame(handle: *mut c_void, frame_fx32: i32) -> i32 {
    let Some(handle) = NonNull::new(handle) else {
        return -1;
    };
    // SAFETY: the C sidecar serializes access to each animation handle during
    // draw/update and does not expose it after its matching free operation.
    let animation = unsafe { &mut *handle.cast::<NnsBcaAnimation>().as_ptr() };
    match catch_unwind(AssertUnwindSafe(|| apply_frame(animation, frame_fx32))) {
        Ok(Ok(count)) => i32::try_from(count).unwrap_or(-1),
        Ok(Err(())) | Err(_) => -1,
    }
}

/// Restaura a pose-base NSBMD sem destruir o adaptador.
///
/// # Safety
///
/// `handle` deve ser um handle vivo retornado por
/// `Arkeon_NNS_G3dBcaCreate`; seu modelo emprestado deve continuar vivo e sem
/// acesso concorrente enquanto a pose é restaurada.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBcaRestore(handle: *mut c_void) -> i32 {
    let Some(handle) = NonNull::new(handle) else {
        return -1;
    };
    // SAFETY: the C sidecar guarantees a live handle and model during removal.
    let animation = unsafe { handle.cast::<NnsBcaAnimation>().as_ref() };
    match catch_unwind(AssertUnwindSafe(|| restore_pose(animation))) {
        Ok(Ok(())) => 0,
        Ok(Err(())) | Err(_) => -1,
    }
}

/// Destrói o estado Rust sem fechar o modelo Eidos.
///
/// # Safety
///
/// `handle` deve ser nulo ou um handle ainda vivo retornado por
/// `Arkeon_NNS_G3dBcaCreate`. Um handle não nulo deve ser destruído exatamente
/// uma vez e não pode ser usado depois desta chamada.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBcaDestroy(handle: *mut c_void) {
    if let Some(handle) = NonNull::new(handle) {
        // SAFETY: each C sidecar calls destroy at most once for its own handle.
        drop(unsafe { Box::from_raw(handle.cast::<NnsBcaAnimation>().as_ptr()) });
    }
}

#[cfg(test)]
mod tests {
    use super::{FX32_ONE, clamp_nitro_frame, make_nns_map_data};

    #[test]
    fn nns_map_data_stores_track_to_node_mappings() {
        let map = make_nns_map_data([2_u8, 0_u8].into_iter(), 3).expect("valid map");
        assert_eq!(map, [0x0102, 0x0100, 0]);
    }

    #[test]
    fn nns_map_data_rejects_tracks_or_bones_outside_the_model() {
        assert!(make_nns_map_data([0_u8, 3_u8].into_iter(), 3).is_err());
        assert!(make_nns_map_data([0_u8, 1_u8].into_iter(), 1).is_err());
    }

    #[test]
    fn nns_frame_clock_clamps_to_last_subframe() {
        assert_eq!(clamp_nitro_frame(-1, 10), Ok(0));
        assert_eq!(
            clamp_nitro_frame(10 * FX32_ONE as i32, 10),
            Ok(10 * FX32_ONE - 1)
        );
        assert_eq!(clamp_nitro_frame(9 * FX32_ONE as i32, 10), Ok(9 * FX32_ONE));
        assert!(clamp_nitro_frame(0, 0).is_err());
    }
}
