@gui @inspector
Feature: Setup Inspector Tabs, Raw Stock, WCS Orientation, Workholding Catalog, Fixture Plates, and Multi-Part Placements
  As a CNC Machinist
  I want to configure raw stock modes and carryover, work coordinate orientation and origin anchors, standard and catalog workholding fixtures, modular fixture plates with grid-snapped pins and clamps, and multi-part placements directly in the Setup Inspector
  So that every clamping setup, datum, and fixture assembly is accurate and reversible before generating toolpaths

  Scenario: Switching raw stock modes, alignment options, and stock carryover in the Setup Inspector updates stock configuration cleanly
    Given an open desktop workspace
    And the workspace contains a multi-setup project with an imported 3D solid model
    When I switch raw stock mode to fixed-box in the Setup Inspector and configure per-axis fixed box alignment
    And I switch raw stock mode to relative-cylinder in the Setup Inspector and configure cylindrical bar options
    And I switch raw stock mode to fixed-cylinder in the Setup Inspector and configure cylindrical bar options
    And I switch raw stock mode to relative-box in the Setup Inspector and toggle asymmetric margins, saw-blank rounding, stock orientation, and carryover
    Then the Setup Inspector updates stock modes, fixed box alignment, cylindrical bar stock options, and carryover state cleanly

  Scenario: Configuring WCS orientation, origin anchors, target bodies, and probed-pin datum in the Setup Inspector updates work coordinates cleanly
    Given an open desktop workspace
    And the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose
    When I filter target bodies, migrate the legacy pose, and switch WCS orientation modes with axis flips and clocking in the Setup Inspector
    And I switch WCS origin source to stock-box in the Setup Inspector and update its datum controls
    And I switch WCS origin source to model-box in the Setup Inspector and update its datum controls
    And I switch WCS origin source to cad-feature in the Setup Inspector and update its datum controls
    And I switch WCS origin source to fixture-datum-pin in the Setup Inspector and update its datum controls
    Then the Setup Inspector applies WCS orientation, origin anchors, legacy pose migration, and probed-pin datum callouts accurately

  Scenario: Adding, configuring, duplicating, and removing standard and catalog workholding fixtures in the Setup Inspector manages fixture geometry cleanly
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I add, configure, duplicate, toggle, and remove vise, V-block, parallels, setup block, toe clamp, spoilboard, keep-out, and rotary fixtures in the Setup Inspector
    Then every workholding fixture type renders its controls and resolved bounds and updates cleanly in the Setup Inspector

  Scenario: Configuring a modular fixture plate, dowel pins, and bolt-down clamps in the Setup Inspector validates and snaps grid hardware cleanly
    Given an open desktop workspace
    And the workspace contains an imported 3D solid model and a setup
    When I add a modular fixture plate, switch plate presets, mount and snap locating pins and bolt-down clamps, and remove hardware in the Setup Inspector
    Then the modular fixture plate editor manages presets, reference datum pins, grid snapping, slot validation status, and hardware removal accurately

  Scenario: Managing multi-part inclusion, XY arrangement, and per-part placement in the Setup Inspector updates setup parts independently
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I toggle part inclusion, arrange parts in XY, switch 3D placement handle modes, and apply per-part orientation presets in the Setup Inspector
    Then the Setup Inspector updates individual part inclusion, XY arrangement, placement handle mode, and part transforms cleanly
