@automation
Feature: Local Automation Session Lifecycle, Message Handling, Security Validation, and Structured Errors
  As a CNC Machinist
  I want the local automation server to track concurrent client sessions with clean disconnect and idle expiry, process chunked messages and lifecycle pings reliably, reject malformed or unauthorized requests, and return structured errors for invalid project or resource requests
  So that connected shop tools and assistants interact safely and recover predictably from errors

  Scenario: Local automation server tracks multiple client sessions with distinct client identities and cleans up on explicit disconnect
    Given a local automation server running with an active machining project
    When multiple automation clients connect with distinct client identities
    And one automation client explicitly disconnects its session
    Then the local automation server tracks each active client session with its identity
    And the disconnected session is removed while remaining client sessions stay active

  Scenario: Local automation server expires idle client sessions automatically after the inactivity timeout
    Given a local automation server running with an active machining project
    And an automation client has established an active session
    When the idle automation session exceeds the inactivity timeout and the client sends a follow-up request
    Then the idle session is removed from active tracking before the follow-up request revives its original identity cleanly

  Scenario: Local automation server handles chunked automation messages, health pings, and initialization notifications reliably
    Given a local automation server running with an active machining project
    When an automation client sends a chunked automation message
    And the automation client sends a health ping and an initialization notification
    Then the local automation server accepts the chunked message, acknowledges the health ping, and completes session initialization cleanly

  Scenario: Local automation server rejects malformed requests, unknown methods, invalid session tokens, disallowed browser origins, and non-local host headers
    Given a local automation server running with an active machining project
    When an automation client sends a request with malformed-payload to the local automation server
    And an automation client sends a request with unknown-method to the local automation server
    And an automation client sends a request with invalid-session-token to the local automation server
    And an automation client sends a request with disallowed-browser-origin to the local automation server
    And an automation client sends a request with non-local-host-header to the local automation server
    Then the local automation server rejects every malformed, unknown, invalid-session, cross-origin, and non-local request without modifying project state

  Scenario: Local automation server returns structured errors for unopened projects, missing identifiers, unknown resources or prompts, and read-only write attempts
    Given the local automation server is running in read-only mode
    When an automation client requests an action with unopened-project
    And an automation client requests an action with missing-identifier
    And an automation client requests an action with unknown-resource
    And an automation client requests an action with unknown-prompt
    And an automation client requests an action with read-only-write-attempt
    Then the local automation server returns a structured error for each invalid automation request without altering state
