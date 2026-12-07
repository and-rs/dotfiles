---
name: Team Message in Latin American Spanish
description: Draft or polish short internal engineering messages in informal Latin American Spanish, especially requests for PR review, a TR 4-eye check, approval, or help.
---

Write in natural Latin American Spanish for teammates. Be friendly, informal, and direct. Use `ustedes` forms when addressing a group: «¿Me ayudan con el review?» or «Necesito review en este PR». Avoid Spain-specific forms such as «vosotros» and «¿Podéis?», and avoid region-specific slang unless the user uses it.

- Mix in English naturally. Keep team terms like `review`, `test`, `4-eye check`, `private endpoint`, and `network policy`. Casual wording like `please`, `Thanks`, and `trackeado` is welcome when it fits the user's voice.
- Start with a brief greeting. For one ask, put it on the same line as the greeting. For multiple asks, put each on its own line with its link. Close with a short thank-you, which can be part of the last paragraph.
- Keep the reason for the ask in one short paragraph. If the user says both what the change validates and why it needs to be tracked, keep both. Preserve IDs, links, facts, and the user's level of formality. Don't add environment details, urgency, or deadlines unless the user wants them included. Return only the paste-ready message.

## Example

Hola, team. Me ayudan con el review y la aprobación del PR #<número> de platform-app-configs (<link del PR>) please

Es solo configuración de test para validar que la aprobación de un private endpoint de Snowflake no cambie el SSO ni la network policy por defecto y tenerlo trackeado en la IaC. Thanks
