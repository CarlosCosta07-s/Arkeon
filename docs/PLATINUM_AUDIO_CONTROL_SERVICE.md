# Serviço de controle de áudio Platinum

## Estado desta implementação

O crate `arkeon-ds-services` contém `platinum_audio`, um plano de controle host determinístico para o ciclo de vida do áudio do jogo.

A implementação cobre:

- Inicialização idempotente do serviço.
- Transições explícitas de disponibilidade do heap lógico e do provider SDAT.
- Tick determinístico que representa o ponto de integração futuro de `NNS_SndMain`; ainda não executa o driver Nitro/NNS.
- Reserva de até 32 handles host para sequências.
- Associação de ID de sequência, player e máscara real de trilhas SSEQ.
- Parada por handle, por ID de sequência e por número de player; parada global.
- Controle de pan e máscara de trilhas por handle.
- Geração por handle para impedir que um handle antigo controle uma sequência que reutilizou o mesmo slot.
- IDs de sequência preservados em toda a faixa `u16`; não reservar `0xFFFF` como sentinela sem evidência do formato.
- Erros explícitos quando a ordem de inicialização não foi respeitada.

## Runtime SDAT conectado ao plano de controle

O crate `arkeon-engine` fornece a camada complementar `PlatinumAudioRuntime`. Ela prepara sequências através do parser SDAT/SSEQ do Arkeon, registra cada player no `SdatAudioEngine` compartilhado e mantém o handle lógico Platinum associado ao owner do mixer.

A máscara enviada ao serviço agora vem da timeline SSEQ efetivamente preparada. O engine expõe a máscara por owner; `AudioEngineOutputSession` encaminha essa consulta e `PlatinumAudioRuntime::start_sequence` registra a máscara no serviço, em vez de marcar indiscriminadamente as 16 trilhas como ocupadas. Falhas após a preparação revertem o registro do mixer para evitar sequência órfã.

O mixer host compartilhado arbitra os 16 canais físicos, acompanha owners independentes e sincroniza os controles de player com as vozes ativas. O host SDL3 pode renderizar blocos PCM desse runtime em 32.768 Hz. Isso é uma integração real entre o parser/player host e o plano de controle; não equivale ainda ao driver de áudio que o código original de Platinum chama.

## O que ainda não faz

O crate `platinum_audio` isoladamente não:

- Implementa a ABI NitroSystem/NNS ou layouts de `NNSSndHandle`, `NNSSndArc` e heap NNS.
- Carrega grupos através de `NNS_SndArc` nem exporta os entrypoints originais `NNS_SndInit` e `NNS_SndMain`.
- Implementa a fila/driver ARM7, respostas, callbacks e ciclo de vida compatível com o SDK.
- Conecta os callsites C reais de `SoundSystem_Init` e `SoundSystem_Tick` ao runtime host.
- Completa todos os comandos SSEQ e a semântica de áudio de Platinum; continuam pendentes itens documentados no inventário de callsites, como portamento/pitch bend, MIDI bank select não zero, SSAR/STRM e WaveOut/MIC.
- Comprova música ou efeitos acionados pelo jogo numa sessão iniciada de ponta a ponta.

Os handles Rust são identificadores internos do host, não ponteiros nem layouts de estruturas NitroSDK. O `PlatinumAudioRuntime` recebe bytes SDAT do chamador; a ligação automática ao NitroFS persistente e ao ciclo de vida de `NitroMain` ainda precisa ser feita.

## Testes

Os testes sintéticos do serviço verificam a ordem de inicialização, transições de estado, ciclo de vida dos handles, rejeição de handles obsoletos após reutilização do slot, parada seletiva por ID/player, atualização da máscara de trilhas, preservação do ID `65535`, desligamento do archive e avanço determinístico do tick.

O engine de áudio também testa a máscara de trilhas por owner, incluindo owners simultâneos e liberação seletiva após parada. Fixtures automatizadas não precisam de dados extraídos do jogo. A CI verde comprova somente as verificações executadas; não comprova a audibilidade do jogo original.

## Próxima integração

O próximo passo não é reimplementar o mixer. É fechar a fronteira de driver exigida pelos callsites Platinum:

1. Fixar os headers Nitro/NNS corretos e os protótipos/layouts transitivos usados pelo código do jogo.
2. Definir a propriedade e o ciclo de vida do heap NNS e do archive SDAT sobre o NitroFS do runtime.
3. Implementar a ponte C/Rust de comandos e respostas/atualizações periódicas, sem tratar um contador de ticks como substituto do driver.
4. Ligar `SoundSystem_Init` e `SoundSystem_Tick` ao backend real, cobrindo falhas, rollback e teardown.
5. Testar BGM/SFX acionados pelos próprios callsites de Platinum numa sessão local, antes de declarar o áudio integrado.

Não declarar áudio de jogo funcional até que música e efeitos chamados pelo código original sejam audíveis numa execução real, com testes separados para Windows, Linux e Android arm64.
