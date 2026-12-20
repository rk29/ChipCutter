@automation
Feature: Local Automation Setup Configuration, Workholding Catalog, Parametric Sketches, Library Profiles, Backplot Verification, and Stock Simulation Probes
  As a CNC Machinist
  I want local automation to configure 4th-axis rotary setups and part poses, place standard workholding fixtures with geometric telemetry, run workholding wizards with jaw mesh export, author parametric sketch entities, manage tool and machine and post profiles, verify multi-tool external G-code across stock shapes, and run stock simulation probes
  So that automated machining workflows cover the full shop-floor job setup and verification lifecycle safely

  Scenario: Local automation configures 4th-axis rotary kinematics and cylindrical stock
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure a 4th-axis B-axis rotary setup with cylindrical stock through local automation
    Then setup inspection reports rotary mode enabled on the Y axis and cylindrical stock bounds

  Scenario: Local automation configures stock-box and model-box work coordinate datums
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure stock-box and model-box WCS datums through local automation
    Then local automation applies both work coordinate datum modes

  Scenario: Local automation configures rigid setup model and per-part poses
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure rigid setup model and per-part poses through local automation
    Then local automation reports an updated model transform and at least 1 part placement

  Scenario: Local automation rejects an invalid rotary axis identifier
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid rotary axis identifier through local automation
    Then local automation returns a structured error for the invalid rotary axis

  Scenario Outline: Local automation places a standard workholding fixture with geometric telemetry
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I place a <fixture> fixture through local automation
    Then local automation lists the placed <fixture> fixture with geometric telemetry

    Examples:
      | fixture                           |
      | low-profile-vise                  |
      | v-block-pair                      |
      | metric-parallels                  |
      | setup-block-pair                  |
      | fixture-plate-with-pins-and-clamp |
      | four-jaw-rotary-chuck             |

  Scenario: Local automation rejects invalid workholding fixture dimensions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid workholding fixture configuration through local automation
    Then local automation returns a structured error for the invalid workholding fixture

  Scenario Outline: Local automation runs a workholding wizard and creates the secondary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    When I run the <wizard> workholding wizard through local automation
    Then the <wizard> workholding wizard creates a second setup with verified geometry and exports

    Examples:
      | wizard             |
      | flip-jig           |
      | fixture-plate-flip |
      | soft-jaws          |

  Scenario: Local automation rejects an unknown workholding wizard identifier
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    When I submit an unknown workholding wizard identifier through local automation
    Then local automation returns a structured error for the unknown workholding wizard

  Scenario: Local automation authors parametric sketch primitives and inspects closed regions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I author parametric sketch primitives through local automation
    Then local automation reports all 8 authored sketch entities
    And local automation reports at least 1 closed sketch region

  Scenario: Local automation translates an entity in an existing parametric sketch
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I translate the sketch circle entity through local automation
    Then local automation confirms the translated sketch entity

  Scenario: Local automation toggles construction mode on a parametric sketch entity
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I enable construction mode on the sketch circle entity through local automation
    Then the sketch circle entity is marked as construction geometry

  Scenario: Local automation extracts machining features from an existing parametric sketch
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I extract machining features from the parametric sketch through local automation
    Then local automation reports at least 1 extracted sketch feature

  Scenario: Local automation removes an entity from an existing parametric sketch
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I remove the sketch circle entity through local automation
    Then the removed sketch circle entity is absent from sketch inspection

  Scenario: Local automation removes an existing parametric sketch from the project
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a two-entity parametric sketch exists in the project
    When I remove the parametric sketch through local automation
    Then the removed parametric sketch is absent from sketch listing

  Scenario: Local automation registers specialty cutters in project and global libraries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add specialty cutters through local automation
    Then all 5 specialty cutters and global cutter inspection persist

  Scenario: Local automation edits a project cutter and attaches a material cutting preset
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I edit the project cutter through local automation
    Then the edited project cutter name and stickout persist in local automation

  Scenario: Local automation clones a custom machine profile into the catalog
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I clone a custom machine profile through local automation
    Then the custom machine profile is listed in the automation machine catalog

  Scenario: Local automation edits an existing custom machine profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom machine profile exists in the automation config directory
    When I edit the custom machine profile through local automation
    Then the custom machine profile reports its updated machine ID

  Scenario: Local automation exports an existing custom machine profile to disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom machine profile exists in the automation config directory
    When I export the custom machine profile through local automation
    Then the exported custom machine profile file exists on disk

  Scenario: Local automation deletes an existing custom machine profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom machine profile exists in the automation config directory
    When I delete the custom machine profile through local automation
    Then the custom machine profile is absent from the automation machine catalog

  Scenario: Local automation imports an exported custom machine profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an exported custom machine profile file exists on disk
    When I import the custom machine profile through local automation
    Then the re-imported custom machine profile is listed in the automation machine catalog

  Scenario: Local automation clones a custom post profile into the catalog
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I clone a custom post profile through local automation
    Then the custom post profile is listed in the automation post catalog

  Scenario: Local automation edits an existing custom post profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom post profile exists in the automation config directory
    When I edit the custom post profile through local automation
    Then the custom post profile reports its updated post ID

  Scenario: Local automation exports an existing custom post profile to disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom post profile exists in the automation config directory
    When I export the custom post profile through local automation
    Then the exported custom post profile file exists on disk

  Scenario: Local automation deletes an existing custom post profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom post profile exists in the automation config directory
    When I delete the custom post profile through local automation
    Then the custom post profile is absent from the automation post catalog

  Scenario: Local automation imports an exported custom post profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an exported custom post profile file exists on disk
    When I import the custom post profile through local automation
    Then the re-imported custom post profile is listed in the automation post catalog

  Scenario: Local automation rejects direct edits to a built-in machine profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to edit a built-in machine profile through local automation
    Then local automation refuses the built-in machine profile edit

  Scenario: Local automation rejects direct edits to a built-in post profile
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attempt to edit a built-in post profile through local automation
    Then local automation refuses the built-in post profile edit

  Scenario Outline: Local automation verifies external G-code across stock definitions and exports stock STL
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I verify an external G-code program with <stock> stock through local automation
    Then local automation passes backplot verification for <stock> stock and exports a non-empty stock STL

    Examples:
      | stock           |
      | explicit-box    |
      | centered-box    |
      | cylindrical-bar |

  Scenario: Local automation rejects invalid external G-code backplot inputs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid stock mode to G-code backplot verification through local automation
    Then local automation returns a structured error for the invalid backplot stock mode

  Scenario: Local automation evaluates stock simulation ray probes and smooth preview metrics
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    When I run stock simulation with ray probes and smooth preview through local automation
    Then local automation reports non-empty ray-probe spans and smooth preview metrics

  Scenario: Local automation verifies holding-tab bridges on a tabbed contour operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And triangular holding tabs shorter than the part height
    When I run holding-tab bridge verification through local automation
    Then local automation reports at least 1 verified holding tab with passing bridge checks

  Scenario: Local automation exports machined stock as a binary STL mesh with positive triangles
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    When I export the simulated stock mesh and report through local automation
    Then local automation writes the stock STL file with positive triangle count and a report file
