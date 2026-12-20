@cam @threading
Feature: Helical Thread Milling
  As a CNC Machinist
  I want helical thread milling to enter and exit smoothly with centerline feed compensation and reject invalid thread configurations
  So that internal threads cut cleanly at the right pitch and chipload without crashing the thread mill

  Scenario: Helical thread milling generates smooth tangential helical entry and exit passes with centerline feed compensation
    Given a threaded-bore-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-thread-mill operation with a thread-mill cutter
    And the operation uses centerline-feed-compensation
    When I generate toolpaths for the setup
    Then the thread milling toolpath enters and exits tangentially with helical arcs at the configured thread pitch
    And the cutting pass feedrate is scaled by the centerline-to-major-diameter compensation ratio

  Scenario Outline: Configuring a thread mill with <cutter> fails with a <error_kind> error
    Given a threaded-bore-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-thread-mill operation with a <cutter> cutter
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with a <error_kind> CAM error

    Examples:
      | cutter                       | error_kind                   |
      | pitch-mismatched-thread-mill | thread-pitch-mismatch        |
      | oversized-thread-mill        | insufficient-pilot-clearance |
