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
use arkeon_renderer::{
    EidosNsbcaAnimation, EidosNsbcaArchive, EidosNsbtaAnimation, EidosNsbtaArchive,
};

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

struct NnsBtaAnimation {
    animation: EidosNsbtaAnimation,
}

/// Resultado C ABI da avaliação de uma transformação BTA por material.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ArkeonNnsBtaTexSrtSample {
    /// Escala S em FX32.
    pub scale_s: i32,
    /// Escala T em FX32.
    pub scale_t: i32,
    /// Seno da rotação em FX16.
    pub sin_r: i32,
    /// Cosseno da rotação em FX16.
    pub cos_r: i32,
    /// Translação S em FX32.
    pub trans_s: i32,
    /// Translação T em FX32.
    pub trans_t: i32,
    /// Flags: bit 0 escala identidade, bit 1 rotação identidade, bit 2 translação identidade.
    pub flags: u32,
}

const BTA_SAMPLE_SCALE_ONE: u32 = 1;
const BTA_SAMPLE_ROTATION_ZERO: u32 = 2;
const BTA_SAMPLE_TRANSLATION_ZERO: u32 = 4;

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

fn apply_frame_with(
    animation: &mut NnsBcaAnimation,
    frame_fx32: i32,
    mut write_local: impl FnMut(u32, &EidosMatrix4) -> Result<(), ()>,
) -> Result<usize, ()> {
    // Sample every track before mutating the model. A malformed curve therefore
    // cannot leave a partially updated skeleton.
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

    // Restore every bind-pose matrix on every frame. Nodes without animation
    // tracks must not retain transforms from an earlier frame.
    for (index, matrix) in animation.bind_pose.iter().enumerate() {
        write_local(u32::try_from(index).map_err(|_| ())?, matrix)?;
    }
    for (index, matrix) in &animation.updates {
        write_local(*index, matrix)?;
    }
    Ok(animation.updates.len())
}

fn apply_frame(animation: &mut NnsBcaAnimation, frame_fx32: i32) -> Result<usize, ()> {
    let model = animation.model;
    apply_frame_with(animation, frame_fx32, |index, matrix| {
        set_node_local(model, index, matrix)
    })
}

fn restore_pose_with(
    animation: &NnsBcaAnimation,
    mut write_local: impl FnMut(u32, &EidosMatrix4) -> Result<(), ()>,
) -> Result<(), ()> {
    for (index, matrix) in animation.bind_pose.iter().enumerate() {
        write_local(u32::try_from(index).map_err(|_| ())?, matrix)?;
    }
    Ok(())
}

fn restore_pose(animation: &NnsBcaAnimation) -> Result<(), ()> {
    restore_pose_with(animation, |index, matrix| {
        set_node_local(animation.model, index, matrix)
    })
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

/// Cria um adaptador para uma animação BTA0 completa.
///
/// O parser copia e valida as curvas antes de retornar.
///
/// # Safety
///
/// O ponteiro bytes deve apontar para length bytes legíveis durante a chamada.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBtaCreate(
    bytes: *const u8,
    length: usize,
    animation_index: u32,
) -> *mut c_void {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if bytes.is_null() || length == 0 || length > 64 * 1024 * 1024 {
            return Err(());
        }
        // SAFETY: caller guarantees this readable span for the duration of parse.
        let data = unsafe { slice::from_raw_parts(bytes, length) };
        let archive = EidosNsbtaArchive::parse(data).map_err(|_| ())?;
        let index = usize::try_from(animation_index).map_err(|_| ())?;
        archive.animation(index).cloned().ok_or(())
    }));
    match result {
        Ok(Ok(animation)) => Box::into_raw(Box::new(NnsBtaAnimation { animation })).cast(),
        Ok(Err(())) | Err(_) => std::ptr::null_mut(),
    }
}

/// Retorna a quantidade de materiais animados pelo recurso.
///
/// # Safety
///
/// handle deve ser nulo ou um handle BTA ainda vivo criado por
/// Arkeon_NNS_G3dBtaCreate.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBtaMaterialCount(handle: *const c_void) -> u32 {
    let Some(handle) = NonNull::new(handle.cast_mut()) else {
        return 0;
    };
    // SAFETY: caller provides a live BTA handle.
    let animation = unsafe { handle.cast::<NnsBtaAnimation>().as_ref() };
    u32::try_from(animation.animation.material_count()).unwrap_or(0)
}

/// Copia o nome de um material para um buffer ASCII de 16 bytes, com NUL.
///
/// # Safety
///
/// handle deve ser um handle BTA vivo. output deve apontar para pelo menos
/// 16 bytes graváveis e exclusivos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBtaCopyMaterialName(
    handle: *const c_void,
    material_index: u32,
    output: *mut u8,
) -> i32 {
    let Some(handle) = NonNull::new(handle.cast_mut()) else {
        return -1;
    };
    if output.is_null() {
        return -1;
    }
    // SAFETY: handle is live and output has sixteen writable bytes per contract.
    let animation = unsafe { handle.cast::<NnsBtaAnimation>().as_ref() };
    let index = match usize::try_from(material_index) {
        Ok(index) => index,
        Err(_) => return -1,
    };
    let Some(name) = animation.animation.material_names().nth(index) else {
        return -1;
    };
    let name = name.as_bytes();
    if name.len() > 16 || !name.is_ascii() {
        return -1;
    }
    // SAFETY: output covers a sixteen-byte writable buffer.
    let bytes = unsafe { slice::from_raw_parts_mut(output, 16) };
    bytes.fill(0);
    bytes[..name.len()].copy_from_slice(name);
    i32::try_from(name.len()).unwrap_or(-1)
}

/// Retorna a duração da animação em FX32.
///
/// # Safety
///
/// handle deve ser nulo ou um handle BTA ainda vivo criado por
/// Arkeon_NNS_G3dBtaCreate.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBtaGetNumFrame(handle: *const c_void) -> i32 {
    let Some(handle) = NonNull::new(handle.cast_mut()) else {
        return 0;
    };
    // SAFETY: caller provides a live BTA handle.
    let animation = unsafe { handle.cast::<NnsBtaAnimation>().as_ref() };
    i32::from(animation.animation.frame_count) << 12
}

/// Retorna o modo de matriz de textura declarado no SRT0.
///
/// # Safety
///
/// handle deve ser nulo ou um handle BTA ainda vivo criado por
/// Arkeon_NNS_G3dBtaCreate.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBtaGetTextureMatrixMode(handle: *const c_void) -> i32 {
    let Some(handle) = NonNull::new(handle.cast_mut()) else {
        return -1;
    };
    // SAFETY: caller provides a live BTA handle.
    let animation = unsafe { handle.cast::<NnsBtaAnimation>().as_ref() };
    i32::from(animation.animation.texture_matrix_mode)
}

/// Amostra um material no frame inteiro usado pelo Nitro BTA.
///
/// # Safety
///
/// handle deve ser um handle BTA vivo; output deve apontar para uma
/// estrutura ArkeonNnsBtaTexSrtSample gravável e exclusiva.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBtaSampleMaterial(
    handle: *const c_void,
    material_index: u32,
    frame: u16,
    output: *mut ArkeonNnsBtaTexSrtSample,
) -> i32 {
    let Some(handle) = NonNull::new(handle.cast_mut()) else {
        return -1;
    };
    if output.is_null() {
        return -1;
    }
    // SAFETY: handle is live and output points to one writable C ABI struct.
    let animation = unsafe { handle.cast::<NnsBtaAnimation>().as_ref() };
    let index = match usize::try_from(material_index) {
        Ok(index) => index,
        Err(_) => return -1,
    };
    let sample = match animation.animation.sample_material(index, frame) {
        Ok(Some(sample)) => sample,
        Ok(None) | Err(_) => return -1,
    };
    let mut flags = 0;
    if sample.scale_one {
        flags |= BTA_SAMPLE_SCALE_ONE;
    }
    if sample.rotation_zero {
        flags |= BTA_SAMPLE_ROTATION_ZERO;
    }
    if sample.translation_zero {
        flags |= BTA_SAMPLE_TRANSLATION_ZERO;
    }
    // SAFETY: output was checked and is exclusively writable for this call.
    unsafe {
        output.write(ArkeonNnsBtaTexSrtSample {
            scale_s: sample.scale_s.unwrap_or(4096),
            scale_t: sample.scale_t.unwrap_or(4096),
            sin_r: i32::from(sample.sin_r.unwrap_or(0)),
            cos_r: i32::from(sample.cos_r.unwrap_or(4096)),
            trans_s: sample.trans_s.unwrap_or(0),
            trans_t: sample.trans_t.unwrap_or(0),
            flags,
        });
    }
    0
}

/// Libera o adaptador BTA sem liberar o arquivo NARC de origem.
///
/// # Safety
///
/// handle deve ser nulo ou um handle BTA ainda vivo criado por
/// Arkeon_NNS_G3dBtaCreate; um handle não nulo deve ser destruído uma vez.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Arkeon_NNS_G3dBtaDestroy(handle: *mut c_void) {
    if let Some(handle) = NonNull::new(handle) {
        // SAFETY: caller guarantees unique ownership of this returned Box.
        drop(unsafe { Box::from_raw(handle.cast::<NnsBtaAnimation>().as_ptr()) });
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EidosMatrix4, EidosModelNode, FX32_ONE, NnsBcaAnimation, NonNull, apply_frame_with,
        clamp_nitro_frame, make_nns_map_data, restore_pose_with,
    };
    use arkeon_renderer::EidosNsbcaArchive;

    fn identity() -> EidosMatrix4 {
        EidosMatrix4 {
            elements: [4096, 0, 0, 0, 0, 4096, 0, 0, 0, 0, 4096, 0, 0, 0, 0, 4096],
        }
    }

    fn node(index: u32, translation: [i32; 3], scale: [i32; 3]) -> EidosModelNode {
        let rotation = identity();
        let mut local = rotation;
        local.elements[0] = scale[0];
        local.elements[5] = scale[1];
        local.elements[10] = scale[2];
        local.elements[3] = translation[0];
        local.elements[7] = translation[1];
        local.elements[11] = translation[2];
        EidosModelNode {
            index,
            name: format!("node{index}"),
            flags: 0,
            has_translation: true,
            has_rotation: true,
            has_scale: true,
            rotation_full: false,
            parent: (index != 0).then_some(0),
            pivot: 0,
            translation,
            scale,
            rotation,
            local,
            world: local,
        }
    }

    fn minimal_bca() -> Vec<u8> {
        let section_start = 20_u32;
        let name_list_size = 40_u32;
        let animation_offset = 8 + name_list_size;
        let track_offset = 22_u16;
        let animation_start = section_start + animation_offset;
        let track_data_size = 12_u32;
        let jnt_size = animation_offset + 22 + 4 + track_data_size;
        let file_size = section_start + jnt_size;
        let mut bytes = vec![0_u8; file_size as usize];
        bytes[0..4].copy_from_slice(b"BCA0");
        bytes[4..6].copy_from_slice(&0xFEFF_u16.to_le_bytes());
        bytes[6..8].copy_from_slice(&0x0100_u16.to_le_bytes());
        bytes[8..12].copy_from_slice(&file_size.to_le_bytes());
        bytes[12..14].copy_from_slice(&16_u16.to_le_bytes());
        bytes[14..16].copy_from_slice(&1_u16.to_le_bytes());
        bytes[16..20].copy_from_slice(&section_start.to_le_bytes());

        let jnt = section_start as usize;
        bytes[jnt..jnt + 4].copy_from_slice(b"JNT0");
        bytes[jnt + 4..jnt + 8].copy_from_slice(&jnt_size.to_le_bytes());
        let name_list = jnt + 8;
        bytes[name_list + 1] = 1;
        bytes[name_list + 2..name_list + 4].copy_from_slice(&(name_list_size as u16).to_le_bytes());
        bytes[name_list + 16..name_list + 18].copy_from_slice(&4_u16.to_le_bytes());
        bytes[name_list + 18..name_list + 20].copy_from_slice(&4_u16.to_le_bytes());
        bytes[name_list + 20..name_list + 24].copy_from_slice(&animation_offset.to_le_bytes());
        bytes[name_list + 24..name_list + 28].copy_from_slice(b"Idle");

        let animation = animation_start as usize;
        bytes[animation..animation + 4].copy_from_slice(b"J\0AC");
        bytes[animation + 4..animation + 6].copy_from_slice(&2_u16.to_le_bytes());
        bytes[animation + 6..animation + 8].copy_from_slice(&1_u16.to_le_bytes());
        bytes[animation + 20..animation + 22].copy_from_slice(&track_offset.to_le_bytes());

        let track = animation + usize::from(track_offset);
        bytes[track..track + 2].copy_from_slice(&0x06F8_u16.to_le_bytes());
        bytes[track + 3] = 0;
        for (offset, value) in [4096_i32, 2048, -1024].into_iter().enumerate() {
            let start = track + 4 + offset * 4;
            bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    fn bca_state() -> NnsBcaAnimation {
        let archive = EidosNsbcaArchive::parse(&minimal_bca()).expect("valid BCA0 fixture");
        let animation = archive.animation(0).expect("animation 0").clone();
        let nodes = vec![
            node(0, [10, 20, 30], [2048, 4096, 6144]),
            node(1, [100, 200, 300], [4096; 3]),
        ];
        let bind_pose = nodes.iter().map(|item| item.local).collect();
        NnsBcaAnimation {
            // These tests inject a writer and never dereference the model handle.
            model: NonNull::dangling(),
            animation,
            nodes,
            bind_pose,
            updates: Vec::new(),
        }
    }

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

    #[test]
    fn bca_frame_restores_untracked_bones_before_applying_the_active_track() {
        let mut animation = bca_state();
        let bind_pose = animation.bind_pose.clone();
        let mut model_pose = [identity(), identity()];
        model_pose[0].elements[3] = 9000;
        model_pose[1].elements[7] = -7000;

        let updated = apply_frame_with(&mut animation, FX32_ONE as i32, |index, matrix| {
            model_pose[index as usize] = *matrix;
            Ok(())
        })
        .expect("frame applies");
        assert_eq!(updated, 1);
        // NSBMD composes local transforms as S * R * T, so translation is
        // affected by the bind-pose scale before it reaches the local matrix.
        assert_eq!(model_pose[0].elements[3], 2048);
        assert_eq!(model_pose[0].elements[7], 2048);
        assert_eq!(model_pose[0].elements[11], -1536);
        assert_eq!(model_pose[0].elements[0], 2048);
        assert_eq!(model_pose[0].elements[5], 4096);
        assert_eq!(model_pose[0].elements[10], 6144);
        assert_eq!(model_pose[1], bind_pose[1]);
    }

    #[test]
    fn bta_c_animation_bridge_samples_a_named_material_from_the_active_render_object() {
        unsafe extern "C" {
            fn Arkeon_NNS_G3dBtaMaterialSampleProbe() -> i32;
        }
        // SAFETY: the C probe owns a bounded synthetic BTA resource and a
        // stack-local render object/sidecar for the duration of the call.
        let result = unsafe { Arkeon_NNS_G3dBtaMaterialSampleProbe() };
        assert_eq!(result, 0, "BTA C bridge probe stage {result}");
    }

    #[test]
    fn bca_pose_restoration_returns_every_bone_to_its_nsbmd_bind_matrix() {
        let animation = bca_state();
        let mut model_pose = [identity(), identity()];
        model_pose[0].elements[3] = 50_000;
        model_pose[1].elements[11] = -50_000;

        restore_pose_with(&animation, |index, matrix| {
            model_pose[index as usize] = *matrix;
            Ok(())
        })
        .expect("pose restores");
        assert_eq!(model_pose.as_slice(), animation.bind_pose.as_slice());
    }
}
