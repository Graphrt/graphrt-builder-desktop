use crate::host::State;

use crate::conversations::models::{Conversation, ConversationCounts, ConversationDetail, ConversationFilter, Message};
use crate::conversations::visuals::CardAnswer;
use crate::error::AppResult;
use crate::state::AppState;

#[crate::host::command]
pub fn list_conversations(
    state: State<'_, AppState>,
    filter: Option<ConversationFilter>,
) -> AppResult<Vec<Conversation>> {
    state.conversations.list_conversations(&filter.unwrap_or_default())
}

#[crate::host::command]
pub fn count_conversations(state: State<'_, AppState>, agent_id: Option<String>) -> AppResult<ConversationCounts> {
    state.conversations.count_conversations(agent_id.as_deref())
}

#[crate::host::command]
pub fn get_conversation(state: State<'_, AppState>, conversation_id: String) -> AppResult<ConversationDetail> {
    state.conversations.get_conversation(&conversation_id)
}

#[crate::host::command]
pub fn start_test_conversation(state: State<'_, AppState>, agent_id: String) -> AppResult<ConversationDetail> {
    state.conversations.start_test_conversation(&agent_id)
}

/// Simulated inbound message for the "Try it" panel; resolves after the bot's turn.
/// `attachments` are the references of files attached to this conversation
/// (`commands::agent_files::pick_chat_attachments`).
#[crate::host::command]
pub async fn send_customer_message(
    state: State<'_, AppState>,
    conversation_id: String,
    text: String,
    attachments: Option<Vec<String>>,
) -> AppResult<ConversationDetail> {
    let attachments = attachments.unwrap_or_default();
    state.conversations.send_customer_message_with_files(&conversation_id, &text, &attachments).await
}

/// A card button pressed in the "Try it" panel; resolves after the bot's turn.
#[crate::host::command]
pub async fn send_customer_card_answer(
    state: State<'_, AppState>,
    conversation_id: String,
    answer: CardAnswer,
) -> AppResult<ConversationDetail> {
    state.conversations.send_customer_card_answer(&conversation_id, answer).await
}

#[crate::host::command]
pub fn take_over(state: State<'_, AppState>, conversation_id: String) -> AppResult<Conversation> {
    state.conversations.take_over(&conversation_id)
}

/// Gives the chat back to the bot. A customer message that came in while the owner held the
/// chat is answered in the background (the reply arrives as a `conversation-event`).
#[crate::host::command]
pub fn hand_back(state: State<'_, AppState>, conversation_id: String) -> AppResult<Conversation> {
    let conversation = state.conversations.hand_back(&conversation_id)?;
    let conversations = state.conversations.clone();
    crate::host::spawn(async move {
        if let Err(error) = conversations.answer_after_hand_back(&conversation_id).await {
            log::warn!("could not answer conversation {conversation_id} after the hand back: {error}");
        }
    });
    Ok(conversation)
}

#[crate::host::command]
pub async fn send_operator_reply(
    state: State<'_, AppState>,
    conversation_id: String,
    text: String,
    attachments: Option<Vec<String>>,
) -> AppResult<Message> {
    let attachments = attachments.unwrap_or_default();
    state.conversations.send_operator_reply_with_files(&conversation_id, &text, &attachments).await
}

#[crate::host::command]
pub fn close_conversation(state: State<'_, AppState>, conversation_id: String) -> AppResult<Conversation> {
    state.conversations.close_conversation(&conversation_id)
}

#[crate::host::command]
pub fn set_bot_enabled(state: State<'_, AppState>, agent_id: String, enabled: bool) -> AppResult<bool> {
    state.conversations.set_bot_enabled(&agent_id, enabled)
}

#[crate::host::command]
pub fn get_bot_enabled(state: State<'_, AppState>, agent_id: String) -> AppResult<bool> {
    state.conversations.is_bot_enabled(&agent_id)
}
