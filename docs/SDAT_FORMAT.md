# Leitor SDAT do Arkeon

## Referência e objetivo

O Eidos trata áudio como um subsistema completo: lê SDAT e os recursos SSEQ, SBNK, SWAR/SWAV e STRM, interpreta sequências, sintetiza amostras e mistura canais antes de entregar o buffer ao dispositivo. O Arkeon deve alcançar capacidade equivalente para os formatos efetivamente usados por Pokémon Platinum, mas com parsers, sequenciador, mixer, API e integração de plataforma próprios.

Referência de comportamento consultada: [Eidos — Audio: the engine and the ARM7 sound driver](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md), HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331` (04/12/2026). Foram também inspecionados os contratos públicos de `engine/audio/player.c`, `engine/audio/mixer.c` e `engine/audio/audio.h`; nenhum código ou asset foi reutilizado.

O contêiner SDAT possui cabeçalho de 0x40 bytes e até quatro blocos: SYMB, INFO, FAT e FILE. SYMB pode estar ausente; INFO, FAT e FILE são necessários para localizar recursos. A FAT usa offsets absolutos em relação ao início do arquivo SDAT e cada entrada ocupa 16 bytes. Referências estruturais: [ReverseEngineering.wiki — SDAT](https://reverseengineering.wiki/index.php/Format%3ASDAT_%28Nitro_sound_archive%29), [NitroStudio2 — Sound Data](https://gota7.github.io/NitroStudio2/specs/soundData.html) e [GBATEK — DS sound files](https://archive.ph/Ws1cO).

## Implementação existente

O módulo Rust `arkeon_nds_format::sdat` fornece `SdatArchive::parse` e mantém os bytes de entrada emprestados, sem copiar os recursos. `SdatArchive::parse_info()` indexa as oito listas INFO; `parse_symbols()` indexa as listas de nomes SYMB e a lista aninhada de SSAR, quando SYMB está presente. O contrato e os campos expostos estão em [docs/SDAT_METADATA.md](SDAT_METADATA.md).

O leitor valida:

- assinatura SDAT, marcador little-endian, versão 1.0, tamanho total e cabeçalho fixo;
- presença opcional de SYMB e contagem coerente de três ou quatro blocos;
- assinaturas e limites de SYMB, INFO, FAT e FILE, inclusive sobreposição entre blocos;
- contagem de entradas, tamanho da tabela FAT e correspondência com a contagem declarada em FILE;
- offsets e tamanhos absolutos de cada recurso dentro da área de dados de FILE.

A API expõe blocos, entradas FAT, fatias dos recursos, classificação das assinaturas SSEQ/SSAR/SBNK/SWAR/STRM e metadados INFO/SYMB. O parser preserva entradas FAT vazias e aceita padding externo ao tamanho interno de um bloco. INFO e SYMB exigem cabeçalho fixo de 0x40 bytes; os offsets das oito listas são relativos ao início do bloco. O módulo `arkeon-nds-format::swar` valida o contêiner SWAR, a tabela de offsets absolutos e os registros SWAVINFO delimitados pelo próximo offset; os bytes codificados continuam emprestados do arquivo.

## Player host, mixer e alocação de canais

O `SdatStereoMixer` soma vozes PCM/PSG incrementais em estéreo, aplica ganho, pan e envelope, satura a soma no intervalo PCM16 e remove vozes concluídas. O pan usa a curva centralizada em 64: no centro, os dois canais preservam o nível; nos extremos a voz é deslocada. `SdatAdsrParameters::to_envelope_config` converte os bytes ADSR para frames do mixer, preservando o sentinela 255 de release desativado. O perfil empírico atualmente usado segue o comportamento descrito no Eidos (ataque máximo de 150 ms, decaimento de 300 ms, liberação de 400 ms com piso de 20 ms e sustain linear); isso é uma escolha explícita de compatibilidade, não uma especificação oficial Nintendo, e ainda precisa ser comparada com sequências Platinum reais.

`SdatSequencePlayer` liga a linha do tempo SSEQ convertida em frames ao resolvedor SDAT e ao mixer. Na preparação, valida que os eventos e notas resolvidas correspondem, cria as fontes PCM/PSG e reserva a capacidade. Durante o render, divide o buffer nos limites de note-on/key-off, ativa vozes no frame exato e envia key-off individual ao envelope. O ganho segue o perfil de referência: volume da sequência × volume atual da trilha × expression × velocity, com cada fator normalizado por 127; pan vem do estado da trilha. CPR/PPR/PLY e prioridade C6 continuam preservados na nota, mas ainda não determinam toda a política de roubo/prioridade.

O player aplica gate mínimo de 50 ms às vozes PSG. Para PCM one-shot, a duração efetiva não pode terminar antes do último frame natural da amostra; a última amostra é sustentada até o fim do gate e da fase release. PCM com loop não usa essa regra de sustentação e termina pela envelope/key-off.

O alocador do player mantém 16 slots físicos separados da polifonia host do mixer, escolhe sempre o primeiro canal livre, retém o slot durante release, descarta uma nota quando todos os slots estão ocupados e incrementa um contador de overflow. Quando uma voz termina, o próximo note-on pode reutilizar o menor slot livre. Os testes verificam 17 notas simultâneas, descarte por falta de canal, retenção durante release e reutilização do canal 0.

Tudo isso é headless e validado com buffers/arquivos sintéticos: não há callback/dispositivo, integração com as chamadas ARM9/SND/ARM7 do jogo nem confirmação com recursos SDAT reais de Platinum. A conversão ADSR é um perfil host empírico, não uma cópia do relógio de interrupções do driver ARM7.

## Limites explícitos

O Arkeon agora tem um **player host headless** que agenda notas SSEQ em PCM/PSG, mistura os buffers e arbitra 16 slots por sequência. Isso ainda **não reproduz áudio dentro do jogo** nem declara suporte funcional durante uma partida: falta integrar o callback/dispositivo host e o caminho real de comandos de som do jogo/driver ARM7. Ainda faltam:

- validar os recursos SSAR e STRM, além de conferir SSEQ/SBNK/SWAR/SWAV reais de Platinum com dados selecionados localmente pelo usuário;
- completar o interpretador por trilha SSEQ: operações e comparações de variáveis, loops e condicionais 0xA0–0xA2 continuam explicitamente não suportados até que seus argumentos sejam confirmados;
- completar a execução SSEQ: operações/comparações de variáveis, loops reais, condicionais 0xA0–0xA2 e semântica de Tie, modulação, portamento e controladores ainda não implementados;
- mapear corretamente a seleção MIDI de bancos não zero para INFO BANK e validar o encadeamento com bancos usados por Platinum;
- completar a arbitragem de prioridades/roubo de canal, regras CPR/PPR/C6, player/trilhas, flags e reservas específicas do driver, em vez de tratar todos os conflitos apenas como overflow;
- validar e executar SSAR e STRM quando forem usados pelo jogo;
- integrar o buffer de áudio à saída de Windows, Linux e Android com pausa/resume, seleção de dispositivo, latência e callback sem alocação; conectar as chamadas ARM9/SND/ARM7 e a rotina de driver original;
- validar o caminho de áudio com recursos e sequências reais de Platinum fornecidos localmente.

Os testes atuais usam apenas buffers sintéticos criados pelo próprio teste. Não dependem de ROM, SDAT extraído, firmware, amostras ou outros dados protegidos.

O parser SSEQ e o decodificador de comandos estão descritos em [docs/SSEQ_FORMAT.md](SSEQ_FORMAT.md). O parser standalone SWAV e o registro reutilizável SWAVINFO estão descritos em [docs/SWAV_FORMAT.md](SWAV_FORMAT.md). Eles validam PCM8, PCM16 e IMA-ADPCM, decodificam esses formatos para PCM16 com limite defensivo e oferecem um cursor sem alocação para reprodução em blocos com repetição. Em ADPCM, o cursor captura e restaura o estado do preditor/índice no ponto de loop. O novo parser SWAR, documentado em [docs/SWAR_FORMAT.md](SWAR_FORMAT.md), resolve os offsets da tabela a partir do início do arquivo e valida os limites de cada amostra. A compatibilidade específica com arquivos reais de Platinum ainda precisa ser confirmada localmente. Isso ainda não é o motor de áudio integrado ao jogo: o player host e o mixer existem, mas não há saída por dispositivo nem ponte com o driver ARM7.

## Próxima etapa

O parser SBNK valida os tipos de instrumento conhecidos, notas por tecla e regiões. `SdatArchive::resolve_sequence_note()` já liga o registro INFO SEQ ao BANK, seleciona o instrumento/tecla e resolve PCM por WAVEARC→SWAR→SWAV; os tipos PSG 2/3 retornam descritores próprios sem inventar uma amostra. O passo seguinte é completar a semântica de variáveis/loops e os recursos SSAR/STRM; depois integrar o player host ao dispositivo de áudio e às chamadas de som de Platinum. A compatibilidade com recursos reais de Platinum ainda precisa ser confirmada localmente.
