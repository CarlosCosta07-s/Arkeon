//! Serviços de compatibilidade para a execução desktop sem conectividade Nitro.
//!
//! O host inicial do Arkeon não cria um CommManager nem uma sessão de comunicação.
//! Estes exports reproduzem somente os estados observáveis do código upstream
//! quando esses objetos não existem: atualização de comunicação não bloqueia o
//! frame, não há reset de comunicação pendente e não há conexão Wi-Fi.
//!
//! Isto não implementa local wireless, Nintendo WFC, Nintendo DWC, troca de
//! dados, matchmaking ou qualquer protocolo online. Quando esses recursos
//! forem integrados, este adaptador deverá ser substituído por uma sessão
//! real, em vez de ser ampliado para simular conexões.
//!
//! A entrada host é baseada em eventos. O ciclo de vida da janela/plataforma
//! gerencia suspensão e retomada; o desktop não tem tampa DS nem o estado de
//! amostragem periódica do touch_pad.c original. Por isso os hooks de tampa não
//! alteram o snapshot de entrada.

/// Resultado Nitro-DWC que permite seguir sem erro de inicialização.
/// O modo Arkeon offline não cria sessão DWC nem indica conectividade.
const DWC_INIT_RESULT_NOERROR: i32 = 0;

/// Inicialização de comunicação solicitada por NitroMain, satisfeita pelo
/// backend explicitamente offline.
///
/// O dispositivo PC não inicializa DWC/WFC: a rotina retorna o resultado
/// neutro de continuação e o restante do runtime mantém CommSys_Update e
/// CommManager no estado sem conexão. Não há login, matchmaking ou tráfego.
#[allow(non_snake_case)]
#[unsafe(export_name = "sub_02038FFC")]
pub extern "C" fn platinum_network_init_offline(_heap_id: i32) -> i32 {
    DWC_INIT_RESULT_NOERROR
}

/// CommSys_Update sem sessão de comunicação ativa.
///
/// O retorno TRUE permite que NitroMain continue a processar aplicações e
/// tarefas no modo offline. TRUE não significa que existe uma conexão.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommSys_Update")]
pub extern "C" fn comm_sys_update_offline() -> i32 {
    1
}

/// No estado sem CommManager, o original informa que o reset de comunicação terminou.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommManager_CheckResetFinished")]
pub extern "C" fn comm_manager_check_reset_finished_offline() -> i32 {
    1
}

/// Sem CommManager alocado, não existe uma operação de comunicação para encerrar.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommManager_ExitOrReset")]
pub extern "C" fn comm_manager_exit_or_reset_offline() -> i32 {
    1
}

/// Sem CommManager alocado, o tipo de reset de comunicação é zero.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommManager_GetResetType")]
pub extern "C" fn comm_manager_get_reset_type_offline() -> u8 {
    0
}

/// O backend desktop inicial não fornece Nintendo WFC.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommManager_IsConnectedToWifi")]
pub extern "C" fn comm_manager_is_connected_to_wifi_offline() -> i32 {
    0
}

/// O host não possui a transição de tampa fechada do hardware DS.
#[allow(non_snake_case)]
#[unsafe(export_name = "BeforeSleep")]
pub extern "C" fn before_sleep_host() {}

/// A retomada do host é tratada pelo ciclo de vida da plataforma.
#[allow(non_snake_case)]
#[unsafe(export_name = "AfterSleep")]
pub extern "C" fn after_sleep_host() {}

#[cfg(test)]
mod tests {
    use super::{
        after_sleep_host, before_sleep_host, comm_manager_check_reset_finished_offline,
        comm_manager_exit_or_reset_offline, comm_manager_get_reset_type_offline,
        comm_manager_is_connected_to_wifi_offline, comm_sys_update_offline,
    };

    #[test]
    fn offline_communication_state_matches_absent_manager_contract() {
        assert_eq!(comm_manager_check_reset_finished_offline(), 1);
        assert_eq!(comm_manager_exit_or_reset_offline(), 1);
        assert_eq!(comm_manager_get_reset_type_offline(), 0);
        assert_eq!(comm_manager_is_connected_to_wifi_offline(), 0);
    }

    #[test]
    fn nitromain_network_init_selects_offline_mode_without_claiming_wifi() {
        assert_eq!(super::platinum_network_init_offline(0), 0);
        assert_eq!(comm_manager_is_connected_to_wifi_offline(), 0);
        assert_eq!(comm_sys_update_offline(), 1);
    }

    #[test]
    fn offline_update_keeps_the_game_frame_running_without_claiming_wifi() {
        assert_eq!(comm_sys_update_offline(), 1);
        assert_eq!(comm_manager_is_connected_to_wifi_offline(), 0);
    }

    #[test]
    fn host_suspend_resume_hooks_are_safe_without_a_ds_lid() {
        before_sleep_host();
        after_sleep_host();
    }
}
