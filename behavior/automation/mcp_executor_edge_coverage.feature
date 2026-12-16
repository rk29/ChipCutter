@automation
Feature: Local Automation Setup Configuration, Workholding Catalog, Parametric Sketches, Library Profiles, Backplot Verification, and Stock Simulation Probes
  As a CNC Machinist
  I want local automation to configure 4th-axis rotary setups and part poses, place every standard workholding fixture with geometric telemetry, run workholding wizards with jaw mesh export, author all parametric sketch entities, manage tool and machine and post profiles, verify multi-tool external G-code across stock shapes, and run stock simulation probes cleanly
  So that automated machining workflows cover the full shop-floor job setup and verification lifecycle safely

  Scenario: Local automation configures 4th-axis rotary setup parameters, stock shapes, work coordinate datums, and part poses accurately
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure 4th-axis rotary parameters, cylindrical stock, work coordinate datums, and part poses through local automation
    Then local automation reports accurate rotary, stock, datum, and part pose settings and rejects invalid rotary axis choices

  Scenario: Local automation places standard workholding fixtures with geometric telemetry and rejects invalid fixture dimensions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I place a low-profile-vise fixture through local automation
    And I place a v-block-pair fixture through local automation
    And I place a metric-parallels fixture through local automation
    And I place a setup-block-pair fixture through local automation
    And I place a fixture-plate-with-pins-and-clamp fixture through local automation
    And I place a four-jaw-rotary-chuck fixture through local automation
    Then local automation lists every placed fixture with valid geometric telemetry and rejects invalid fixture configurations

  Scenario: Local automation runs two-sided flip-jig, modular fixture-plate, and soft-jaw workholding wizards with printable jaw export
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    When I run the flip-jig workholding wizard through local automation
    And I run the fixture-plate-flip workholding wizard through local automation
    And I run the soft-jaws workholding wizard through local automation
    Then local automation produces valid two-sided setups, aligned dowel pin layouts, and exported soft-jaw mesh files

  Scenario: Local automation authors and edits parametric sketch shapes including rectangles, circles, slots, polygons, polylines, hole patterns, and engraved text
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I author, inspect, translate, toggle construction mode on, and remove parametric sketch shapes through local automation
    Then local automation preserves every authored parametric sketch entity and updates closed sketch regions accurately

  Scenario: Local automation manages specialty tool library cutters, machine profiles, and post-processor profiles with export and import
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I manage specialty cutters, custom machine definitions, and custom post-processor profiles with export and import through local automation
    Then local automation persists tool, machine, and post profile changes while protecting built-in profiles from direct edits

  Scenario: Local automation verifies multi-tool external G-code across box and cylindrical stock definitions and exports the machined stock mesh
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I verify an external G-code program with explicit-box stock through local automation
    And I verify an external G-code program with centered-box stock through local automation
    And I verify an external G-code program with cylindrical-bar stock through local automation
    Then local automation verifies every multi-tool external G-code program, exports a non-empty machined stock mesh, and rejects invalid backplot inputs

  Scenario: Local automation runs volumetric and heightfield stock simulation with ray probes, smooth preview, holding-tab checks, and machined stock export
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And triangular holding tabs shorter than the part height
    When I run extended stock simulation probes, smooth preview evaluation, holding-tab checks, and stock mesh export through local automation
    Then local automation reports consistent stock ray-probe spans, smooth preview metrics, verified holding tabs, and a valid exported stock mesh
