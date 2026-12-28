@simulation
Feature: User-Configured Stock Simulation Routing and Composable Preconditions
  As a CNC Machinist
  I want stock simulation to follow my default or configured engine, compute backend, and resolution settings without hidden secondary passes, and toolpath generation preconditions to match direct generation with explicit outcome verification
  So that stock verification and toolpath generation behave identically across desktop settings, command-line options, and automation workflows

  @ignore
  Scenario Outline: Default stock simulation selects the expected simulation engine for a <setup_kind> setup
    Given a stock-simulation-routing <setup_kind> project with default simulation settings
    And toolpaths have been generated for the setup
    When I run stock simulation
    Then stock simulation completes with the expected <expected_engine> engine
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology
    And configured stock simulation reports zero critical diagnostics

    Examples:
      | setup_kind      | expected_engine |
      | 3-axis-25d      | top-down-25d    |
      | 3d-volumetric   | volumetric-3d   |
      | 4th-axis-rotary | rotary-4-axis   |

  @ignore
  Scenario: Explicit user simulation settings govern subsequent stock simulation runs
    Given a pocketed-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    And simulation engine is configured to volumetric-3d
    And simulation compute backend is configured to cpu
    And simulation resolution is configured to fine
    When I run stock simulation
    Then stock simulation completes with the expected volumetric-3d engine
    And stock simulation executed on the cpu compute backend at fine resolution
    And stock simulation reports positive material removal and zero critical errors

  @ignore
  Scenario: Single-pass GPU compute backend configuration executes on GPU without an unrequested CPU pass
    Given a overhanging-roof 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-adaptive operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    And simulation engine is configured to volumetric-3d
    And simulation compute backend is configured to gpu
    And simulation resolution is configured to standard
    When I run stock simulation
    Then stock simulation executed on the gpu compute backend at standard resolution
    And stock simulation recorded exactly 1 simulation pass
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

  @ignore
  Scenario: Composable toolpath generation precondition matches direct toolpath generation output
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    When I inspect the generated toolpath summary for the setup
    Then every enabled operation in the setup has a generated toolpath with positive cutting distance
    And the toolpath generation precondition matches direct toolpath generation counts and bounds

  @ignore
  Scenario: Generating toolpaths on a setup with zero enabled operations defers empty-output verification to assertions
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And every operation in the setup is suppressed
    When I generate toolpaths for the setup
    Then toolpath generation completes with zero generated toolpaths
    And toolpath generation reports zero execution errors

  @ignore
  Scenario Outline: Invalid simulation configuration value <fault_kind> is rejected with a specific error
    Given a pocketed-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    When I apply invalid simulation configuration <fault_kind>
    Then the simulation configuration command is rejected with error code <fault_kind>

    Examples:
      | fault_kind                |
      | unknown-simulation-engine |
      | unknown-compute-backend   |
      | unknown-resolution-tier   |
