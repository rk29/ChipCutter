@automation
Feature: Local CAM automation and desktop assistant collaboration
  As a CNC Machinist
  I want to automate CAM setup, verification, and G-code generation through a local automation server and collaborate live with the desktop workspace
  So that scripted workflows and assistants stay safe, reversible, and consistent with the desktop application

  Scenario: Default read-only local automation server serves inspection requests and refuses project edits
    Given a randomized valid flat-plate machining job specification for automated CAM authoring
    When I probe the local automation server in default read-only mode
    Then read-only mode serves catalog inspection queries
    And read-only mode refuses mutating project edits with --allow-write guidance

  Scenario: Write-enabled local automation server authors, verifies, and posts a machining job
    Given a randomized valid flat-plate machining job specification for automated CAM authoring
    When I author and save the machining job through the write-enabled local automation server
    And I validate, simulate, and build G-code for the automated machining job through the local automation server
    Then write-enabled automation passes project validation and stock simulation with zero rapid crashes or gouges
    And automated G-code generation writes at least 1 G-code file and a build summary

  Scenario: Local automation server rejects unauthenticated binds, unauthorized requests, and cross-origin requests
    Given a local automation server configured with access token protection and an active machining project
    When I attempt an unauthenticated network bind and send unauthorized and cross-origin edit requests
    Then unauthenticated network binds, HTTP 401 unauthorized requests, and HTTP 403 cross-origin requests are refused without modifying the project

  Scenario: Local automation server applies an authorized edit request with a valid access token
    Given a local automation server configured with access token protection and an active machining project
    When I send an authorized edit request with the configured access token
    Then the authorized edit adds the new operation to the active project

  Scenario: Invoking Undo reverts an authorized edit applied through the local automation server
    Given a local automation server configured with access token protection and an active machining project
    And an authorized edit request has been applied through the local automation server
    When I invoke Undo on the local automation server
    Then the active project reverts to its exact prior operation list

  @gui
  Scenario: Desktop automation inspects live session state matching the active project
    Given a desktop session with an open machining project and the embedded local automation server enabled
    When I inspect the live desktop session state through the automation server
    Then the live session report matches the open desktop project

  @gui
  Scenario: Desktop automation switches viewport camera presets and display layer toggles
    Given a desktop session with an open machining project and the embedded local automation server enabled
    When I switch the viewport camera view and toggle display layers through the automation server
    Then the viewport camera and display layer toggles take effect

  @gui
  Scenario: Desktop automation captures a viewport PNG preview at the requested resolution
    Given a desktop session with an open machining project and the embedded local automation server enabled
    When I capture a viewport preview image through the automation server
    Then the captured viewport preview is a valid non-empty PNG matching the requested pixel dimensions
