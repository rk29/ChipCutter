@automation
Feature: Local Automation Session Lifecycle, Message Handling, Security Validation, and Structured Errors
  As a CNC Machinist
  I want the local automation server to track concurrent client sessions with explicit disconnect and idle expiry, process chunked messages and lifecycle pings, reject malformed or unauthorized requests, and return structured errors for invalid project or resource requests
  So that connected shop tools and assistants interact safely and recover predictably from errors

  Scenario: Local automation server tracks multiple concurrent client sessions with distinct client identities
    Given a local automation server running with an active machining project
    When multiple automation clients connect with distinct client identities
    Then the local automation server tracks each active client session with its identity

  Scenario: Local automation server removes an explicitly disconnected client session while siblings stay active
    Given a local automation server running with an active machining project
    And multiple automation clients have connected with distinct client identities
    When one automation client explicitly disconnects its session
    Then the disconnected session is removed
    And remaining client sessions stay active

  Scenario: Local automation server expires an idle client session after the inactivity timeout
    Given a local automation server running with an active machining project
    And an automation client has established an active session
    When the idle automation session exceeds the inactivity timeout
    Then the active session count is 0

  Scenario: Local automation server re-registers an expired client identity on a follow-up request
    Given a local automation server running with an active machining project
    And an automation client has established an active session
    And the idle automation session has expired after the inactivity timeout
    When the expired automation client sends a follow-up request
    Then the follow-up request re-registers the original client identity as 1 active session

  Scenario: Local automation server processes a chunked HTTP JSON-RPC request
    Given a local automation server running with an active machining project
    When an automation client sends a chunked automation message
    Then the chunked automation request returns HTTP 200 with the active project name

  Scenario: Local automation server responds to health check, ping, and session initialization
    Given a local automation server running with an active machining project
    When the automation client sends a health ping and an initialization notification
    Then the health endpoint and ping return HTTP 200 and session initialization returns HTTP 202

  Scenario Outline: Local automation server rejects invalid HTTP and JSON-RPC requests without mutating project state
    Given a local automation server running with an active machining project
    When an automation client sends a request with <case> to the local automation server
    Then the local automation server refuses <case> with its expected status and leaves the project unchanged

    Examples:
      | case                      |
      | malformed-payload         |
      | unknown-method            |
      | invalid-session-token     |
      | disallowed-browser-origin |
      | non-local-host-header     |

  Scenario Outline: Local automation server returns a structured error for invalid executor requests
    Given the local automation server is running in read-only mode
    When an automation client requests an action with <case>
    Then the local automation server returns a structured error for <case> without altering state

    Examples:
      | case                    |
      | unopened-project        |
      | missing-identifier      |
      | unknown-resource        |
      | unknown-prompt          |
      | read-only-write-attempt |
