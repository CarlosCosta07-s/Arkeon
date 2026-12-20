//! Modelo de entrada do teclado virtual, independente de renderizador e plataforma.
//!
//! O adaptador de UI pode desenhar este modelo e encaminhar teclas do controle,
//! toque ou teclado físico para a mesma máquina de estados. A implementação
//! não cria uma janela nem apresenta elementos visuais.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Limite máximo de caracteres aceito por um campo do teclado virtual.
pub const MAX_VIRTUAL_KEYBOARD_CHARACTERS: usize = 64;

static QWERTY_LOWER_ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
static QWERTY_UPPER_ROWS: [&str; 3] = ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"];
static SYMBOL_ROWS: [&str; 3] = ["1234567890", "@#$%&*-+()", "!?'\":;_.,/"];

/// Tipo do campo que está recebendo entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualKeyboardField {
    /// Texto que pode ser exibido sem mascaramento.
    Text,
    /// Senha que começa mascarada e pode ser revelada explicitamente.
    Password,
}

/// Layout atual das teclas de caractere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualKeyboardLayout {
    /// Layout QWERTY com letras.
    Qwerty,
    /// Layout de números e símbolos.
    Symbols,
}

/// Estado de caixa do teclado QWERTY.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualKeyboardCase {
    /// Letras minúsculas.
    Lowercase,
    /// Letras maiúsculas.
    Uppercase,
}

/// Ação enviada ao modelo por um botão virtual ou por um adaptador de entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualKeyboardKey {
    /// Insere a tecla de caractere respeitando a caixa atual do QWERTY.
    Character(char),
    /// Insere um espaço.
    Space,
    /// Apaga o caractere anterior ao cursor.
    Backspace,
    /// Apaga o caractere sob o cursor.
    Delete,
    /// Move o cursor uma posição para a esquerda.
    CursorLeft,
    /// Move o cursor uma posição para a direita.
    CursorRight,
    /// Alterna entre letras maiúsculas e minúsculas.
    ToggleCase,
    /// Alterna entre QWERTY e símbolos.
    ToggleLayout,
    /// Revela ou mascara novamente um campo de senha.
    TogglePasswordVisibility,
    /// Confirma o texto e encerra a edição.
    Confirm,
    /// Cancela a edição e encerra o teclado.
    Cancel,
}

/// Resultado de uma ação aplicada ao teclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualKeyboardUpdate {
    /// O texto, cursor ou estado do teclado foi alterado.
    Updated,
    /// A ação era válida, mas não mudou o estado.
    Unchanged,
    /// O limite do campo foi atingido; nenhum caractere adicional foi inserido.
    LimitReached,
    /// O texto foi confirmado.
    Confirmed,
    /// A edição foi cancelada.
    Cancelled,
}

/// Resultado final de uma edição encerrada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VirtualKeyboardOutcome {
    /// Texto aceito pelo usuário.
    Confirmed(String),
    /// Edição cancelada; o chamador deve descartar o rascunho.
    Cancelled,
}

/// Erros de criação ou uso do teclado virtual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VirtualKeyboardError {
    /// Limite precisa estar entre 1 e 64 caracteres.
    InvalidCharacterLimit(usize),
    /// O texto inicial excede o limite solicitado.
    InitialTextExceedsLimit {
        /// Quantidade de caracteres do texto inicial.
        actual: usize,
        /// Limite máximo configurado para o campo.
        maximum: usize,
    },
    /// A entrada contém caractere de controle.
    ControlCharacter,
    /// Posição solicitada para o cursor ultrapassa o fim do texto.
    CursorOutOfBounds {
        /// Posição solicitada em caracteres Unicode.
        requested: usize,
        /// Comprimento atual do texto em caracteres Unicode.
        length: usize,
    },
    /// O teclado já foi confirmado ou cancelado.
    Closed,
}

impl Display for VirtualKeyboardError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCharacterLimit(value) => {
                write!(formatter, "limite de caracteres inválido: {value}")
            }
            Self::InitialTextExceedsLimit { actual, maximum } => write!(
                formatter,
                "texto inicial contém {actual} caracteres; limite do campo: {maximum}"
            ),
            Self::ControlCharacter => {
                write!(formatter, "entrada contém caractere de controle")
            }
            Self::CursorOutOfBounds { requested, length } => write!(
                formatter,
                "posição do cursor {requested} excede o tamanho do texto {length}"
            ),
            Self::Closed => write!(formatter, "teclado virtual já foi encerrado"),
        }
    }
}

impl Error for VirtualKeyboardError {}

/// Estado editável de um teclado virtual com cursor e campos mascarados.
///
/// A posição do cursor é medida em valores Unicode char, não em bytes UTF-8.
/// O modelo não desenha a interface: a camada de apresentação usa character_rows
/// e encaminha ações para press_key ou texto do teclado físico para
/// insert_physical_text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualKeyboard {
    characters: Vec<char>,
    cursor: usize,
    maximum: usize,
    field: VirtualKeyboardField,
    layout: VirtualKeyboardLayout,
    letter_case: VirtualKeyboardCase,
    password_visible: bool,
    outcome: Option<VirtualKeyboardOutcome>,
}

impl VirtualKeyboard {
    /// Cria um campo de texto com limite configurável de até 64 caracteres.
    pub fn new(
        initial_text: &str,
        maximum: usize,
        field: VirtualKeyboardField,
    ) -> Result<Self, VirtualKeyboardError> {
        if !(1..=MAX_VIRTUAL_KEYBOARD_CHARACTERS).contains(&maximum) {
            return Err(VirtualKeyboardError::InvalidCharacterLimit(maximum));
        }
        if initial_text.chars().any(char::is_control) {
            return Err(VirtualKeyboardError::ControlCharacter);
        }
        let characters: Vec<char> = initial_text.chars().collect();
        if characters.len() > maximum {
            return Err(VirtualKeyboardError::InitialTextExceedsLimit {
                actual: characters.len(),
                maximum,
            });
        }
        let cursor = characters.len();
        Ok(Self {
            characters,
            cursor,
            maximum,
            field,
            layout: VirtualKeyboardLayout::Qwerty,
            letter_case: VirtualKeyboardCase::Lowercase,
            password_visible: field == VirtualKeyboardField::Text,
            outcome: None,
        })
    }

    /// Conteúdo atual do campo, sem mascaramento.
    #[must_use]
    pub fn text(&self) -> String {
        self.characters.iter().collect()
    }

    /// Conteúdo para exibição, mascarado quando o campo de senha está oculto.
    #[must_use]
    pub fn display_text(&self) -> String {
        if self.field == VirtualKeyboardField::Password && !self.password_visible {
            "•".repeat(self.characters.len())
        } else {
            self.text()
        }
    }

    /// Caracteres armazenados, na ordem atual.
    #[must_use]
    pub fn characters(&self) -> &[char] {
        &self.characters
    }

    /// Posição do cursor em caracteres Unicode.
    #[must_use]
    pub const fn cursor(&self) -> usize {
        self.cursor
    }

    /// Move o cursor para uma posição de caractere, por exemplo após toque no campo.
    pub fn set_cursor(
        &mut self,
        position: usize,
    ) -> Result<VirtualKeyboardUpdate, VirtualKeyboardError> {
        self.ensure_open()?;
        if position > self.characters.len() {
            return Err(VirtualKeyboardError::CursorOutOfBounds {
                requested: position,
                length: self.characters.len(),
            });
        }
        if self.cursor == position {
            Ok(VirtualKeyboardUpdate::Unchanged)
        } else {
            self.cursor = position;
            Ok(VirtualKeyboardUpdate::Updated)
        }
    }

    /// Limite máximo configurado para o campo.
    #[must_use]
    pub const fn maximum(&self) -> usize {
        self.maximum
    }

    /// Quantidade atual de caracteres.
    #[must_use]
    pub fn len(&self) -> usize {
        self.characters.len()
    }

    /// Informa se o campo está vazio.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.characters.is_empty()
    }

    /// Layout de teclas ativo.
    #[must_use]
    pub const fn layout(&self) -> VirtualKeyboardLayout {
        self.layout
    }

    /// Estado de caixa do teclado.
    #[must_use]
    pub const fn letter_case(&self) -> VirtualKeyboardCase {
        self.letter_case
    }

    /// Informa se o campo de senha está atualmente revelado.
    #[must_use]
    pub const fn password_visible(&self) -> bool {
        self.password_visible
    }

    /// Linhas de caracteres que a camada visual deve apresentar.
    #[must_use]
    pub const fn character_rows(&self) -> &'static [&'static str; 3] {
        match (self.layout, self.letter_case) {
            (VirtualKeyboardLayout::Qwerty, VirtualKeyboardCase::Lowercase) => &QWERTY_LOWER_ROWS,
            (VirtualKeyboardLayout::Qwerty, VirtualKeyboardCase::Uppercase) => &QWERTY_UPPER_ROWS,
            (VirtualKeyboardLayout::Symbols, _) => &SYMBOL_ROWS,
        }
    }

    /// Resultado final, disponível após Confirm ou Cancel.
    #[must_use]
    pub fn outcome(&self) -> Option<&VirtualKeyboardOutcome> {
        self.outcome.as_ref()
    }

    /// Insere texto digitado por teclado físico, sem aplicar a caixa do QWERTY.
    ///
    /// Quando o texto excede o espaço restante, a parte que cabe é inserida e
    /// LimitReached informa que houve truncamento por limite.
    pub fn insert_physical_text(
        &mut self,
        text: &str,
    ) -> Result<VirtualKeyboardUpdate, VirtualKeyboardError> {
        self.ensure_open()?;
        if text.chars().any(char::is_control) {
            return Err(VirtualKeyboardError::ControlCharacter);
        }
        let mut inserted = false;
        for character in text.chars() {
            if self.characters.len() == self.maximum {
                return Ok(VirtualKeyboardUpdate::LimitReached);
            }
            self.characters.insert(self.cursor, character);
            self.cursor += 1;
            inserted = true;
        }
        Ok(if inserted {
            VirtualKeyboardUpdate::Updated
        } else {
            VirtualKeyboardUpdate::Unchanged
        })
    }

    /// Aplica uma tecla de edição, navegação, layout ou encerramento.
    pub fn press_key(
        &mut self,
        key: VirtualKeyboardKey,
    ) -> Result<VirtualKeyboardUpdate, VirtualKeyboardError> {
        self.ensure_open()?;
        match key {
            VirtualKeyboardKey::Character(character) => {
                if character.is_control() {
                    return Err(VirtualKeyboardError::ControlCharacter);
                }
                let transformed: Vec<char> = match self.letter_case {
                    VirtualKeyboardCase::Lowercase => vec![character],
                    VirtualKeyboardCase::Uppercase => character.to_uppercase().collect(),
                };
                self.insert_characters(&transformed)
            }
            VirtualKeyboardKey::Space => self.insert_characters(&[' ']),
            VirtualKeyboardKey::Backspace => {
                if self.cursor == 0 {
                    Ok(VirtualKeyboardUpdate::Unchanged)
                } else {
                    self.characters.remove(self.cursor - 1);
                    self.cursor -= 1;
                    Ok(VirtualKeyboardUpdate::Updated)
                }
            }
            VirtualKeyboardKey::Delete => {
                if self.cursor >= self.characters.len() {
                    Ok(VirtualKeyboardUpdate::Unchanged)
                } else {
                    self.characters.remove(self.cursor);
                    Ok(VirtualKeyboardUpdate::Updated)
                }
            }
            VirtualKeyboardKey::CursorLeft => {
                if self.cursor == 0 {
                    Ok(VirtualKeyboardUpdate::Unchanged)
                } else {
                    self.cursor -= 1;
                    Ok(VirtualKeyboardUpdate::Updated)
                }
            }
            VirtualKeyboardKey::CursorRight => {
                if self.cursor >= self.characters.len() {
                    Ok(VirtualKeyboardUpdate::Unchanged)
                } else {
                    self.cursor += 1;
                    Ok(VirtualKeyboardUpdate::Updated)
                }
            }
            VirtualKeyboardKey::ToggleCase => {
                self.letter_case = match self.letter_case {
                    VirtualKeyboardCase::Lowercase => VirtualKeyboardCase::Uppercase,
                    VirtualKeyboardCase::Uppercase => VirtualKeyboardCase::Lowercase,
                };
                Ok(VirtualKeyboardUpdate::Updated)
            }
            VirtualKeyboardKey::ToggleLayout => {
                self.layout = match self.layout {
                    VirtualKeyboardLayout::Qwerty => VirtualKeyboardLayout::Symbols,
                    VirtualKeyboardLayout::Symbols => VirtualKeyboardLayout::Qwerty,
                };
                Ok(VirtualKeyboardUpdate::Updated)
            }
            VirtualKeyboardKey::TogglePasswordVisibility => {
                if self.field == VirtualKeyboardField::Password {
                    self.password_visible = !self.password_visible;
                    Ok(VirtualKeyboardUpdate::Updated)
                } else {
                    Ok(VirtualKeyboardUpdate::Unchanged)
                }
            }
            VirtualKeyboardKey::Confirm => {
                self.outcome = Some(VirtualKeyboardOutcome::Confirmed(self.text()));
                Ok(VirtualKeyboardUpdate::Confirmed)
            }
            VirtualKeyboardKey::Cancel => {
                self.outcome = Some(VirtualKeyboardOutcome::Cancelled);
                Ok(VirtualKeyboardUpdate::Cancelled)
            }
        }
    }

    fn ensure_open(&self) -> Result<(), VirtualKeyboardError> {
        if self.outcome.is_some() {
            Err(VirtualKeyboardError::Closed)
        } else {
            Ok(())
        }
    }

    fn insert_characters(
        &mut self,
        characters: &[char],
    ) -> Result<VirtualKeyboardUpdate, VirtualKeyboardError> {
        if characters.iter().any(|character| character.is_control()) {
            return Err(VirtualKeyboardError::ControlCharacter);
        }
        if characters.is_empty() {
            return Ok(VirtualKeyboardUpdate::Unchanged);
        }
        let remaining = self.maximum - self.characters.len();
        if remaining == 0 {
            return Ok(VirtualKeyboardUpdate::LimitReached);
        }
        let inserted = characters.len().min(remaining);
        self.characters.splice(
            self.cursor..self.cursor,
            characters[..inserted].iter().copied(),
        );
        self.cursor += inserted;
        Ok(if inserted == characters.len() {
            VirtualKeyboardUpdate::Updated
        } else {
            VirtualKeyboardUpdate::LimitReached
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyboard(initial: &str, maximum: usize, field: VirtualKeyboardField) -> VirtualKeyboard {
        VirtualKeyboard::new(initial, maximum, field).unwrap()
    }

    #[test]
    fn qwerty_case_and_symbol_layouts_are_available() {
        let mut keyboard = keyboard("", 64, VirtualKeyboardField::Text);
        assert_eq!(keyboard.character_rows(), &QWERTY_LOWER_ROWS);

        keyboard.press_key(VirtualKeyboardKey::ToggleCase).unwrap();
        assert_eq!(keyboard.character_rows(), &QWERTY_UPPER_ROWS);
        keyboard
            .press_key(VirtualKeyboardKey::Character('a'))
            .unwrap();
        assert_eq!(keyboard.text(), "A");

        keyboard
            .press_key(VirtualKeyboardKey::ToggleLayout)
            .unwrap();
        assert_eq!(keyboard.layout(), VirtualKeyboardLayout::Symbols);
        assert_eq!(keyboard.character_rows(), &SYMBOL_ROWS);
        keyboard
            .press_key(VirtualKeyboardKey::ToggleLayout)
            .unwrap();
        assert_eq!(keyboard.layout(), VirtualKeyboardLayout::Qwerty);
    }

    #[test]
    fn cursor_inserts_and_deletes_at_the_selected_position() {
        let mut keyboard = keyboard("ac", 64, VirtualKeyboardField::Text);
        keyboard.press_key(VirtualKeyboardKey::CursorLeft).unwrap();
        keyboard
            .press_key(VirtualKeyboardKey::Character('b'))
            .unwrap();
        assert_eq!(keyboard.text(), "abc");
        assert_eq!(keyboard.cursor(), 2);

        keyboard.press_key(VirtualKeyboardKey::Backspace).unwrap();
        assert_eq!(keyboard.text(), "ac");
        assert_eq!(keyboard.cursor(), 1);

        keyboard.press_key(VirtualKeyboardKey::Delete).unwrap();
        assert_eq!(keyboard.text(), "a");
    }

    #[test]
    fn cursor_can_be_placed_by_character_index_for_pointer_input() {
        let mut keyboard = keyboard("abc", 64, VirtualKeyboardField::Text);
        assert_eq!(
            keyboard.set_cursor(1).unwrap(),
            VirtualKeyboardUpdate::Updated
        );
        keyboard
            .press_key(VirtualKeyboardKey::Character('X'))
            .unwrap();
        assert_eq!(keyboard.text(), "aXbc");
        assert_eq!(keyboard.cursor(), 2);
        assert_eq!(
            keyboard.set_cursor(5),
            Err(VirtualKeyboardError::CursorOutOfBounds {
                requested: 5,
                length: 4,
            })
        );
    }

    #[test]
    fn password_is_masked_until_show_is_toggled() {
        let mut keyboard = keyboard("secret", 64, VirtualKeyboardField::Password);
        assert_eq!(keyboard.display_text(), "••••••");
        assert!(!keyboard.password_visible());

        keyboard
            .press_key(VirtualKeyboardKey::TogglePasswordVisibility)
            .unwrap();
        assert_eq!(keyboard.display_text(), "secret");
        assert!(keyboard.password_visible());

        keyboard
            .press_key(VirtualKeyboardKey::TogglePasswordVisibility)
            .unwrap();
        assert_eq!(keyboard.display_text(), "••••••");
    }

    #[test]
    fn input_limit_counts_unicode_characters_and_never_exceeds_64() {
        let mut keyboard = keyboard(
            "",
            MAX_VIRTUAL_KEYBOARD_CHARACTERS,
            VirtualKeyboardField::Text,
        );
        assert_eq!(
            keyboard.insert_physical_text(&"á".repeat(64)).unwrap(),
            VirtualKeyboardUpdate::Updated
        );
        assert_eq!(keyboard.len(), 64);
        assert_eq!(
            keyboard
                .press_key(VirtualKeyboardKey::Character('x'))
                .unwrap(),
            VirtualKeyboardUpdate::LimitReached
        );
        assert_eq!(keyboard.len(), 64);
        assert_eq!(keyboard.text(), "á".repeat(64));
    }

    #[test]
    fn physical_input_preserves_case_and_inserts_at_cursor() {
        let mut keyboard = keyboard("ab", 64, VirtualKeyboardField::Text);
        keyboard.press_key(VirtualKeyboardKey::CursorLeft).unwrap();
        keyboard.insert_physical_text("XY").unwrap();
        assert_eq!(keyboard.text(), "aXYb");
        assert_eq!(keyboard.cursor(), 3);
    }

    #[test]
    fn confirm_and_cancel_close_the_model() {
        let mut confirmed = keyboard("trainer", 64, VirtualKeyboardField::Text);
        assert_eq!(
            confirmed.press_key(VirtualKeyboardKey::Confirm).unwrap(),
            VirtualKeyboardUpdate::Confirmed
        );
        assert_eq!(
            confirmed.outcome(),
            Some(&VirtualKeyboardOutcome::Confirmed("trainer".to_owned()))
        );
        assert_eq!(
            confirmed.press_key(VirtualKeyboardKey::Character('!')),
            Err(VirtualKeyboardError::Closed)
        );

        let mut cancelled = keyboard("draft", 64, VirtualKeyboardField::Text);
        assert_eq!(
            cancelled.press_key(VirtualKeyboardKey::Cancel).unwrap(),
            VirtualKeyboardUpdate::Cancelled
        );
        assert_eq!(
            cancelled.outcome(),
            Some(&VirtualKeyboardOutcome::Cancelled)
        );
    }

    #[test]
    fn rejects_invalid_limits_initial_text_and_control_characters() {
        assert_eq!(
            VirtualKeyboard::new("", 0, VirtualKeyboardField::Text).unwrap_err(),
            VirtualKeyboardError::InvalidCharacterLimit(0)
        );
        assert_eq!(
            VirtualKeyboard::new("", 65, VirtualKeyboardField::Text).unwrap_err(),
            VirtualKeyboardError::InvalidCharacterLimit(65)
        );
        assert_eq!(
            VirtualKeyboard::new("long", 3, VirtualKeyboardField::Text).unwrap_err(),
            VirtualKeyboardError::InitialTextExceedsLimit {
                actual: 4,
                maximum: 3,
            }
        );
        assert_eq!(
            VirtualKeyboard::new("bad\ntext", 64, VirtualKeyboardField::Text).unwrap_err(),
            VirtualKeyboardError::ControlCharacter
        );

        let mut keyboard = keyboard("", 64, VirtualKeyboardField::Text);
        assert_eq!(
            keyboard.insert_physical_text("bad\ntext"),
            Err(VirtualKeyboardError::ControlCharacter)
        );
        assert!(keyboard.is_empty());
    }
}
