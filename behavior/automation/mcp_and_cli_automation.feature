@automation
Feature: Local CAM automation and desktop assistant collaboration
  As a CNC Machinist
  I want to automate CAM setup, verification, and G-code generation through a local automation server and collaborate live with the desktop workspace
  So that scripted workflows and assistants stay safe, reversible, and consistent with the desktop application

  Scenario: Automated CAM workflow authors, verifies, and posts a machining job over the local automation server
    Given a randomized valid flat-plate machining job specification for automated CAM authoring
    When I probe the local automation server in default read-only mode
    And I author and save the machining job through the write-enabled local automation server
    And I validate, simulate, and build G-code for the automated machining job through the local automation server
    Then read-only mode allows inspection requests while refusing project edits with write-enable guidance
    And write-enabled automation passes project validation and stock simulation with zero rapid crashes or gouges
    And automated G-code generation writes verified G-code output and a build summary

  Scenario: Local automation server rejects unauthorized or cross-origin requests and preserves Undo history
    Given a local automation server configured with access token protection and an active machining project
    When I attempt an unauthenticated network bind and send unauthorized and cross-origin edit requests
    And I send an authorized edit request with the configured access token and invoke Undo
    Then unauthenticated network binds, unauthorized requests, and cross-origin requests are refused without modifying the project
    And the authorized edit applies cleanly to the active project
    And Undo restores the exact prior project state

  @gui
  Scenario: Desktop automation inspects live session state, switches camera views, and captures a viewport preview
    Given a desktop session with an open machining project and the embedded local automation server enabled
    When I inspect the live desktop session state through the automation server
    And I switch the viewport camera view and toggle display layers through the automation server
    And I capture a viewport preview image through the automation server
    Then the live session report matches the open desktop project
    And the viewport camera and display layer toggles take effect
    And the captured viewport preview is a valid non-empty image matching the requested dimensions
