# Serviço de controle de áudio Platinum

## Estado desta implementação

O crate `arkeon-ds-services` contém `platinum_audio`, um plano de controle host determinístico para o ciclo de vida inicial do áudio do jogo.

A implementação cobre:

- Inicialização idempotente do serviço.
- Transições explícitas de disponibilidade do heap e do provider SDAT.
- Tick determinístico correspondente ao ponto de integração futuro de `NNS_SndMain`.
- Reserva de até 32 handles host para sequências.
- Associação de ID de sequência, player e máscara de trilhas.
- Parada por handle, por ID de sequência e por número de player; parada global.\n- Controle de pan e máscara de trilhas por handle.
- Geração por handle para impedir que um handle antigo controle uma sequência que reutilizou o mesmo slot.\n- IDs de sequência preservados em toda a faixa `u16`; não reservar `0xFFFF` como sentinela sem evidência do formato.
- Erros explícitos quando a ordem de inicialização não foi respeitada.

## O que ainda não faz

Este módulo **não** é uma implementação da ABI NitroSystem/NNS e não deve ser conectado diretamente a callsites C como se já fosse `NNS_SndHandle`. Ele também não:

- Carrega grupos, SSEQ, SBNK ou SWAR do SDAT.
- Resolve índices INFO, bancos MIDI ou overrides.
- Executa eventos de trilha SSEQ.
- Gerencia prioridade/roubo global dos 16 canais de hardware.
- Produz PCM, mistura vozes ou abre dispositivos de áudio.
- Implementa fade, callbacks de término, SSAR, STRM, WaveOut ou captura MIC.

Os handles Rust são identificadores internos do host, não ponteiros nem layouts de estruturas do NitroSDK.

## Testes

Os testes sintéticos do módulo verificam a ordem de inicialização, transições de estado, ciclo de vida dos handles, rejeição de handles obsoletos após reutilização do slot, parada seletiva por ID/player, atualização da máscara de trilhas, preservação do ID `65535`, desligamento do archive e avanço determinístico do tick. Nenhum dado extraído de jogo é necessário.

## Próxima integração

O próximo passo é mapear os protótipos e os tipos concretos dos headers Nitro/NNS usados pelos callsites de Platinum. Só depois disso deve ser criado um adaptador C/Rust estreito, com teste de tamanho, alinhamento, offsets e convenção de chamada. O adaptador deve converter handles reais em identificadores internos sem expor referências Rust à ABI.

A conexão com `SdatSequencePlayer` deve vir após o carregamento correto de INFO/SEQ/BANK/WAVEARC e a definição da política de canais compartilhados. Não declarar áudio do jogo funcional até que BGM e SFX acionados pelo código de Platinum sejam audíveis em uma sessão real.
