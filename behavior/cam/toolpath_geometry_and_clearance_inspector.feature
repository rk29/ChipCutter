@cam @measurement
Feature: Toolpath Geometry, Kinematics, and Clearance Inspector
  As a CNC Machinist
  I want to inspect generated toolpaths for exact Z levels, stepdowns, entry modes, tab alignment, climb share, feed modulation, rotary bounds, and minimum clearances to clamps, keep-outs, and chucks
  So that I can audit cutting intent and collision safety across desktop, command-line, and automation interfaces before running simulation

  @ignore
  Scenario: Toolpath inspector reports cutting Z levels, stepdown compliance, pass count, and cutting distance
    Given a variable "max_stepdown" with an arbitrary value between 1.5 and 3.0
    And a prismatic-pocket-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter using maximum stepdown $max_stepdown mm
    And baseline toolpaths have been generated for the setup
    When I inspect the generated toolpath for the active operation
    Then I expect that toolpath distinct Z-level count is >= 2
    And I expect that toolpath maximum stepdown is <= $(max_stepdown + 0.05) mm
    And I expect that toolpath pass count is >= 2
    And I expect that toolpath cutting distance is > 0 mm

  @ignore
  Scenario Outline: Toolpath inspector classifies <entry_mode> entry moves for pocket clearing
    Given a pocket-entry-test 3D model for <entry_mode>
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation configured for <entry_mode> with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I inspect the generated toolpath for the active operation
    Then the inspected toolpath reports <entry_mode> entry classification
    And I expect that toolpath cutting distance is > 0 mm

    Examples:
      | entry_mode     |
      | helical-ramp   |
      | open-air-entry |

  @ignore
  Scenario: Toolpath inspector measures minimum clearances to workholding clamps, keep-out regions, and rapid retract planes
    Given a variable "avoid_margin" with an arbitrary value between 2.0 and 5.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock and toe clamps
    And a keep-out region with clearance margin $avoid_margin mm
    And a facing operation with a flat-endmill cutter avoiding fixtures and keep-out regions
    And baseline toolpaths have been generated for the setup
    When I inspect the generated toolpath for the active operation
    Then I expect that toolpath minimum fixture clearance is >= $(avoid_margin - 0.1) mm
    And I expect that toolpath minimum keep-out clearance is >= $(avoid_margin - 0.1) mm
    And I expect that toolpath minimum rapid retract Z clears the clamp top height

  @ignore
  Scenario: Toolpath inspector verifies holding-tab marker alignment and minimum tab bridge clearance height
    Given a variable "tab_height" with an arbitrary value between 1.5 and 3.5
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter and holding tabs of height $tab_height mm
    And baseline toolpaths have been generated for the setup
    When I inspect the generated toolpath for the active operation
    Then I expect that toolpath tab marker count is >= 2
    And I expect that toolpath tab ramp center error is <= 0.1 mm
    And I expect that toolpath minimum tab bridge Z is >= $(tab_height - 0.05) mm

  @ignore
  Scenario: Toolpath inspector reports climb cutting share and engagement-aware corner feedrate slowdowns
    Given a prismatic-pocket-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter and engagement-aware feedrate optimization enabled
    And baseline toolpaths have been generated for the setup
    When I inspect the generated toolpath for the active operation
    Then I expect that toolpath climb cutting share is >= 80.0 %
    And I expect that toolpath minimum cutting feedrate is < toolpath maximum cutting feedrate
    And I expect that toolpath corner slowdown count is >= 1

  @ignore
  Scenario: Toolpath inspector reports rotary angular bounds and minimum chuck clearance for 4-axis machining
    Given a rotary-cylinder-with-pocket 3D model
    And a 4-axis rotary setup with cylindrical stock and a rotary chuck fixture
    And a rotary-indexed operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I inspect the generated toolpath for the active operation
    Then I expect that toolpath rotary angular span is > 0 degrees
    And I expect that toolpath minimum chuck clearance is > 0 mm

  @ignore
  Scenario Outline: Inspecting a toolpath with an invalid <fault> request is rejected with a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I submit an invalid <fault> toolpath inspection query
    Then the toolpath inspection query is rejected with a <fault> error

    Examples:
      | fault                        |
      | ungenerated-operation        |
      | out-of-range-operation-index |
