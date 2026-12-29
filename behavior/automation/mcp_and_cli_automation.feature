@automation
Feature: Local CAM automation and desktop assistant collaboration
  As a CNC Machinist
  I want to automate CAM setup, verification, and G-code generation through a local automation server and collaborate live with the desktop workspace
  So that scripted workflows and assistants stay safe, reversible, and consistent with the desktop application

  Scenario: Write-enabled local automation server authors, verifies, and posts a machining job
    Given a randomized valid flat-plate machining job specification for automated CAM authoring
    And the machining job has been authored through the local automation server
    When I verify the automated machining job through the local automation server
    And I build G-code for the automated machining job through the local automation server
    Then write-enabled automation passes project validation
    And write-enabled automation passes stock simulation with zero rapid crashes or gouges
    And automated G-code generation writes at least 1 G-code file and a build summary

  Scenario: Local automation server rejects unauthenticated binds, unauthorized requests, and cross-origin requests
    Given a local automation server configured with access token protection and an active machining project
    When I probe transport security guards on the local automation server
    Then unauthenticated non-loopback network binds are refused
    And unauthorized edit requests return HTTP 401 without modifying the project
    And cross-origin edit requests return HTTP 403 without modifying the project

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
