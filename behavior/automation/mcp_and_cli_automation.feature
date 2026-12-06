@automation
Feature: Local CAM automation and desktop assistant collaboration
  As a CNC Machinist
  I want to automate CAM setup, verification, and G-code generation through a local automation server and collaborate live with the desktop workspace
  So that scripted workflows and assistants stay safe, reversible, and consistent with the desktop application

  Scenario: Automated CAM workflow authors, verifies, and posts a machining job over the local automation server
    Given a randomized valid flat-plate machining job specification for automated CAM authoring
    When I verify read-only mode protection and then author, validate, simulate, and post the machining job through the local automation server
    Then read-only mode refuses project edits while write-enabled automation completes validation and stock simulation with zero rapid crashes or gouges and posts verified G-code

  Scenario: Local automation server rejects unauthorized or cross-origin requests and preserves Undo history
    Given a local automation server configured with access token protection and an active machining project
    When I send unauthorized, wrong-token, cross-origin, and unauthenticated network bind requests followed by an authorized edit and Undo
    Then unauthorized, cross-origin, and unauthenticated network bind attempts are refused without modifying the project while the authorized edit applies cleanly and Undo restores the prior state

  @gui
  Scenario: Desktop automation inspects live session state, switches camera views, and captures a viewport preview
    Given a desktop session with an open machining project and the embedded local automation server enabled
    When I inspect live session state, switch the viewport camera view, toggle display layers, and capture a viewport preview image through the automation server
    Then the session report matches the open project, the camera and visibility toggles take effect, and the captured viewport preview is a valid non-empty image
