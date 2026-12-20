# Modelo de port nativo e integração seletiva

**Direção aprovada:** aproveitar componentes genéricos já implementados e licenciados, integrar o código original de Pokémon Platinum e manter no Arkeon as adaptações específicas do jogo.

O Arkeon é um port nativo. O executável de PC não emula uma CPU ARM: compila unidades C de Platinum para o host e fornece serviços hospedeiros compatíveis com as chamadas e o estado de hardware usados por essas unidades.

## Papel de cada referência

O Eidos tem dois papéis diferentes:

1. **Referência funcional contínua:** observar seu comportamento, cobertura, arquitetura de alto nível, fluxos de usuário e critérios de qualidade.
2. **Fonte permitida de componentes reutilizáveis:** importar ou adaptar partes genéricas cobertas pela licença MIT, desde que cada arquivo, dependência e interface passe pela auditoria de `docs/EIDOS_REUSE_POLICY.md`.

A estratégia não é copiar o repositório inteiro nem transplantar o port de Pokémon Black/White. É selecionar os componentes técnicos que reduzem trabalho duplicado — por exemplo, composição 2D, execução gráfica 3D, mixer de áudio e temporização — e ligá-los aos serviços, registradores, formatos e dados de Platinum.

A licença MIT da raiz do Eidos não cobre automaticamente dependências, submódulos, arquivos de terceiros, o repositório separado `aletheia`, nem qualquer ROM ou asset de jogo. Preserve o texto da licença e os avisos de copyright dos arquivos reutilizados. Registre revisão, caminhos, modificações, dependências e testes em `third_party/eidos/THIRD_PARTY_NOTICES.md` e nos documentos de integração.

## Fronteira de propriedade e proveniência

| Parte | Origem e responsabilidade |
| --- | --- |
| Unidades de gameplay, sistemas e dados estruturais do jogo | `pret/pokeplatinum`, conforme a autorização específica e os créditos registrados em `docs/UPSTREAM_ATTRIBUTION.md` |
| Componentes genéricos do motor 2D/3D, áudio e frame reutilizados | Arquivos MIT selecionados de `Project-Holon/eidos`, isolados em `third_party/eidos` |
| Memória guest, ABI, serviços OS/FS/IRQ/IPC, compatibilidade e adaptadores Platinum | Implementações e contratos do Arkeon |
| Janela, ciclo de vida, entrada e apresentação do aplicativo PC | Host do Arkeon; componentes de terceiros só entram após auditoria independente |
| ROM, firmware, saves e arquivos extraídos | Arquivos locais do usuário; nunca versionados |

A fonte `pret/pokeplatinum` não apresenta uma licença geral na raiz do repositório consultado. A autorização específica comunicada ao responsável do Arkeon não deve ser apresentada como uma licença geral concedida a terceiros. Preserve os créditos de pret, os avisos originais e a proveniência por unidade. Não misture código ou dados de Black/White com o código Platinum.

## Arquitetura atual do Arkeon

```text
pret/pokeplatinum — unidades C originais de Platinum
                    |
             ABI C / serviços DS
                    |
       Runtime, memória e sessão Arkeon
                    |
        Adaptadores de hardware Platinum
                    |
       Componentes MIT selecionados do Eidos
          2D · 3D · áudio · temporização
                    |
       Host PC Arkeon — Winit / WGPU
                    |
             Windows x64 primeiro
```

A arquitetura é multilíngue. C11 é usado para os componentes nativos reutilizados e para as unidades C de jogo; Rust coordena sessões, memória, serviços, ferramentas e fronteiras seguras; a plataforma hospedeira possui seus próprios adaptadores. Não reescreva um componente funcional apenas para padronizar a linguagem.

## Componentes reutilizados e limites atuais

A revisão de proveniência registrada em `third_party/eidos/THIRD_PARTY_NOTICES.md` identifica a origem MIT como `Project-Holon/eidos`, revisão `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce`.

- `crates/eidos-native` compila uma lista explícita de unidades C do motor 2D, 3D, áudio e frame. Não importa o CMake completo do Eidos nem sua árvore de jogo.
- O bridge 2D conecta a composição do Eidos aos snapshots de registradores, VRAM, paletas e OAM de Platinum.
- O bridge 3D encaminha comandos da FIFO GX guest aos ports diretos do motor 3D reutilizado e publica o framebuffer e resultados GX de volta à sessão guest.
- `EidosAudioSession` consome os bytes SDAT obtidos pelo VFS de Platinum e produz PCM host. A ligação do driver de jogo e do dispositivo de áudio permanece pendente.
- O host ativo usa Winit/WGPU. A janela, o ciclo de vida e o presenter já aceitam eventos e frames, mas o binário de diagnóstico ainda abre uma janela sem executar NitroMain.
- As fontes SDL3/OpenGL e SDL3 GPU preservadas no repositório não significam que esses backends estejam ativos no caminho principal.

Esses componentes não demonstram, isoladamente, que o jogo iniciou. A execução do código original, a temporização de VBlank/IRQ, a apresentação de frames alimentados por Platinum e o áudio do jogo precisam estar conectados e testados como uma sessão integrada.

## Integração das unidades originais de Platinum

A árvore upstream é sincronizada em `external/pokeplatinum`, diretório local ignorado pelo Git e fixado por `scripts/sync_pokeplatinum.sh`. Cada grupo de fontes host precisa de:
- revisão upstream fixa e créditos preservados;
- inventário de unidades, headers, símbolos externos e dependências;
- compatibilidade de ABI, ponteiros, alinhamento e layout de estruturas;
- implementação real para serviços DS chamados;
- testes de contrato e testes de integração;
- ausência de ROM, asset ou dados de jogo no repositório e na CI.

Uma unidade compilar isoladamente não comprova que seus chamadores estejam resolvidos nem que o jogo possa executá-la. Símbolos ainda não implementados devem falhar explicitamente; não crie stubs que finjam sucesso.

## Prioridade de desenvolvimento: PC primeiro

O próximo marco não é aumentar o número de parsers ou adicionar telas sem gameplay. É alcançar o primeiro boot visual real de Platinum no PC.

1. Manter a CI verde e corrigir regressões antes de ampliar a integração.
2. Fechar a cadeia de inicialização original: `NitroMain`, `InitSystem`, save, serviços OS/FS, ApplicationManager, overlays e dependências de abertura.
3. Fazer o scheduler e `OS_WaitIrq` dirigirem a cadência real: o host produz VBlank/IRQ quando o jogo aguarda; não deve executar um segundo loop de gameplay.
4. Conectar a saída do frame Platinum ao `HostRenderHandle` e ao presenter WGPU. A janela deve mostrar pixels produzidos pela sessão real, não uma tela simulada.
5. Integrar entrada e áudio do jogo, validar shutdown/reset e executar smoke tests em Windows x64.
6. Depois de estabilizar o caminho PC, validar Linux e só então priorizar o aplicativo Android.

O plano verificável, com estado atual e critérios de aceitação, está em [`PC_FIRST_BOOT_PLAN.md`](PC_FIRST_BOOT_PLAN.md).

## Regras permanentes

- Reutilize apenas arquivos e dependências cuja licença e procedência tenham sido verificadas.
- Preserve os avisos MIT de cada trecho substancial incorporado.
- Não incorpore gameplay de Black/White, fontes de `aletheia`, ROMs, saves, assets ou dados extraídos.
- Obtenha a lógica do jogo exclusivamente da fonte autorizada de Platinum e preserve os créditos de pret.
- Trabalhe somente em `main`; não sobrescreva trabalho concorrente.
- Marque uma etapa como concluída somente após implementação, integração e verificação reproduzível na plataforma indicada.
